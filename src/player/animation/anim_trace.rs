//! Golden trace of Roadside's animation maths, recorded on today's code before
//! the `gt_anim` swap and compared bit for bit after it.
//!
//! [`trace`] writes ten sections, one `TRACE anim` row each:
//!
//! - `roles`: both rigs' bone name of every role, and the role of every name.
//! - `stride`: the stride phase over gaits, phases, displacements and facings,
//!   non-finite and underflowing ones included.
//! - `contact` and `lift`: every gait and side over 129 phases (and two outside
//!   the cycle), the lift at five mud efforts.
//! - `solve` and `bounded`: the two-bone solver, unbounded and bounded, on
//!   hand-made legs (bent, straight, folded, degenerate) against targets that are
//!   in reach, out of reach and not numbers, then on 200 seeded legs.
//! - `bind`: the leg binding on the prone fixture and on its failures.
//! - `frames`: the real animation graph and schedules of `feet_regression.rs`
//!   (walk, idle, walk, pause, resume, cull, graph back, crouch walk, run, idle
//!   and a slump, then a rig built before the clip ran), every frame's eight bone
//!   transforms and both ankles.
//! - `death`: every death motion's pose on a time grid, and `posed_root` and
//!   `posed_bone` on seeded inputs.
//! - `rigs`: a scripted app of hidden and seen rigs, a removed mesh, a rig with
//!   two meshes and a far copy kept running through the share-sight system.
//!
//! The controller records the fixture:
//!
//! ```text
//! pwq test --single "golden baseline before the gt_anim swap" --nocapture --ignored record_anim_trace
//! grep -h '^TRACE anim ' <job log> | cut -d' ' -f3- > tests/fixtures/anim_trace.csv
//! ```
//!
//! and compares it with `pwq test anim_trace_matches_the_fixture`. The
//! comparison is of strings, exact by design: the crate must give the same
//! `f32`s, to the last bit. Only the [`adapter`] module is ported.
//!
//! Floats are written with `{}` (the shortest text that reads back as the same
//! `f32`); a `Vec3` is `x y z` and a `Quat` `x y z w`; `-` is `None`. No random
//! number comes from outside this file, and none of the seeded inputs uses a
//! trigonometric function, so a row differs only through the code under trace.

use bevy::animation::AnimatedBy;
use bevy::camera::visibility::ViewVisibility;
use bevy::mesh::skinning::SkinnedMesh;

use super::super::super::dying::{BoneRole, pose};
use super::*;
use adapter::{posed_bone, posed_root};

/// Everything the `gt_anim` swap rewrites.
mod adapter {
    use bevy::camera::visibility::VisibilitySystems;
    use bevy::ecs::system::{ScheduleSystem, SystemState};
    use bevy::light::SimulationLightSystems;
    use bevy::prelude::*;

    use crate::player::animation::death_rig::role_pose;
    use crate::player::animation::dying::{BoneRole, DyingPose};
    use crate::player::animation::feet::{
        bind_feet, contact_weight, solve_leg, solve_two_link, swing_lift,
    };
    use crate::player::animation::{DeathMotion, Gait, Rig, advance_stride_phase};
    pub(crate) use gt_anim::SeenRigs;
    use gt_anim::{freeze_unseen_rigs, note_seen_rigs};

    /// The death pose's root, as the game lays it: the pose as a `RolePose`.
    pub fn posed_root(
        base: &Transform,
        pose: &DyingPose,
        motion: DeathMotion,
        frame: Quat,
    ) -> Transform {
        gt_anim::posed_root(base, &role_pose(pose, motion, frame))
    }

    pub fn posed_bone(frame: Quat, base: Quat, turn: Quat) -> Quat {
        gt_anim::posed_bone(frame, base, turn)
    }

    pub fn advance(phase: f32, gait: Gait, displacement: Vec2, forward: Vec2) -> f32 {
        advance_stride_phase(phase, gait, displacement, forward)
    }

    pub fn contact(gait: Gait, phase: f32, side: usize) -> f32 {
        contact_weight(gait, phase, side)
    }

    pub fn lift(gait: Gait, phase: f32, side: usize, mud: f32) -> f32 {
        swing_lift(gait, phase, side, mud)
    }

    pub fn solve(
        hip: Vec3,
        knee: Vec3,
        ankle: Vec3,
        target: Vec3,
        forward: Vec3,
    ) -> Option<(Quat, Quat)> {
        solve_two_link(hip, knee, ankle, target, forward)
    }

    pub fn bounded(
        hip: Vec3,
        knee: Vec3,
        ankle: Vec3,
        target: Vec3,
        forward: Vec3,
    ) -> Option<(Quat, Quat)> {
        solve_leg(hip, knee, ankle, target, forward)
    }

    /// The hips, each leg's thigh, shin and foot, and each leg's sole.
    pub type Bound = (Option<Entity>, [[Entity; 3]; 2], [f32; 2]);

    pub fn bind(world: &mut World, model: Entity) -> Option<Bound> {
        let mut state: SystemState<(Query<&Children>, Query<&Name>, TransformHelper)> =
            SystemState::new(world);
        let (children, names, transforms) = state.get(world).expect("rig queries");
        let rig = bind_feet(model, &children, &names, &transforms)?;
        let soles = rig.legs.each_ref().map(|leg| leg.sole);
        let legs = rig.legs.map(|leg| [leg.thigh, leg.shin, leg.foot]);
        Some((rig.hips, legs, soles))
    }

    pub fn role_name(rig: Rig, role: BoneRole) -> &'static str {
        rig.bone(role)
    }

    pub fn role_of(rig: Rig, bone: &str) -> Option<BoneRole> {
        rig.role(bone)
    }

    /// The freeze, in the order the game runs it, with `share` between the
    /// note and the freeze.
    pub fn install_rigs<M>(app: &mut App, share: impl IntoScheduleConfigs<ScheduleSystem, M>) {
        app.init_resource::<SeenRigs>().add_systems(
            PostUpdate,
            (note_seen_rigs, share, freeze_unseen_rigs)
                .chain()
                .after(VisibilitySystems::CheckVisibility)
                .after(SimulationLightSystems::CheckLightVisibility),
        );
    }

    pub fn is_seen(rigs: &SeenRigs, player: Entity) -> bool {
        rigs.is_seen(player)
    }

    pub fn mark_seen(rigs: &mut SeenRigs, player: Entity) {
        rigs.mark_seen(player);
    }
}

// `{}` prints the shortest text that reads back as the same `f32`.
fn join(values: impl IntoIterator<Item = f32>, separator: &str) -> String {
    let texts: Vec<String> = values.into_iter().map(|value| value.to_string()).collect();
    texts.join(separator)
}

fn csv(values: impl IntoIterator<Item = f32>) -> String {
    join(values, ",")
}

fn vec3(value: Vec3) -> String {
    join(value.to_array(), " ")
}

fn quat(value: Quat) -> String {
    join(value.to_array(), " ")
}

fn turns(turns: Option<(Quat, Quat)>) -> String {
    turns.map_or_else(
        || "-".to_owned(),
        |(thigh, shin)| format!("{},{}", quat(thigh), quat(shin)),
    )
}

fn ordinal(spawned: &[Entity], entity: Entity) -> String {
    spawned
        .iter()
        .position(|&candidate| candidate == entity)
        .map_or_else(|| "-".to_owned(), |position| position.to_string())
}

const SEED: u64 = 0x5EED_A11F;

/// A local xorshift64: the trace owes nothing to a crate's generator.
struct Xorshift(u64);

impl Xorshift {
    fn step(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    /// In `[0, 1)`: the top 24 bits are exact in an `f32`.
    fn unit(&mut self) -> f32 {
        (self.step() >> 40) as f32 / 16_777_216.0
    }

    /// In `[-1, 1)`.
    fn signed(&mut self) -> f32 {
        self.unit() * 2.0 - 1.0
    }

    /// Each coordinate within `reach` of zero.
    fn offset(&mut self, reach: f32) -> Vec3 {
        let x = self.signed();
        let y = self.signed();
        let z = self.signed();
        Vec3::new(x, y, z) * reach
    }

    /// A random rotation by normalising a random four-vector (square roots
    /// only).
    fn rotation(&mut self) -> Quat {
        let x = self.signed();
        let y = self.signed();
        let z = self.signed();
        let w = self.signed();
        Quat::from_xyzw(x, y, z, w).normalize()
    }
}

const GAITS: [Gait; 9] = [
    Gait::Idle,
    Gait::Walk,
    Gait::Run,
    Gait::CrouchIdle,
    Gait::CrouchWalk,
    Gait::Jump,
    Gait::Crawl,
    Gait::Prone,
    Gait::Climb,
];

fn role_rows(rows: &mut Vec<String>) {
    let strangers = ["thigh.L.001", "Thigh.L", "", "Hips"];
    for rig in [Rig::Stalker, Rig::Humanoid] {
        for role in BoneRole::ALL {
            rows.push(format!(
                "roles,name,{rig:?},{role:?},{}",
                adapter::role_name(rig, role)
            ));
        }
    }
    let names: Vec<&str> = [Rig::Stalker, Rig::Humanoid]
        .into_iter()
        .flat_map(|rig| BoneRole::ALL.map(|role| adapter::role_name(rig, role)))
        .collect();
    for rig in [Rig::Stalker, Rig::Humanoid] {
        let extra: &[&str] = if rig == Rig::Stalker { &strangers } else { &[] };
        for &bone in names.iter().chain(extra) {
            let role =
                adapter::role_of(rig, bone).map_or_else(|| "-".to_owned(), |r| format!("{r:?}"));
            rows.push(format!("roles,of,{rig:?},{bone},{role}"));
        }
    }
}

fn stride_rows(rows: &mut Vec<String>) {
    let displacements = [
        (0.0, 0.3),
        (0.0, -0.15),
        (0.2, 0.1),
        (0.0, 0.0),
        (3.0, 4.0),
        (f32::NAN, 0.0),
        (f32::INFINITY, 0.0),
        (1e-30, 0.0),
    ];
    let forwards = [(0.0, 1.0), (0.6, 0.8), (0.0, 0.0)];
    for gait in [
        Gait::Walk,
        Gait::Run,
        Gait::CrouchWalk,
        Gait::Crawl,
        Gait::Idle,
        Gait::Jump,
    ] {
        for phase in [0.0, 0.1, 0.37, 0.99] {
            for (x, y) in displacements {
                let moved = forwards.map(|(fx, fy)| {
                    adapter::advance(phase, gait, Vec2::new(x, y), Vec2::new(fx, fy))
                });
                rows.push(format!("stride,{gait:?},{phase},{x},{y},{}", csv(moved)));
            }
        }
    }
}

/// 129 phases over one cycle, then one before it and one after it.
fn phases() -> impl Iterator<Item = f32> {
    (0..=128).map(|k| k as f32 / 128.0).chain([-0.25, 1.25])
}

fn curve_rows(rows: &mut Vec<String>) {
    for gait in GAITS {
        for side in 0..2 {
            let weights = phases().map(|phase| adapter::contact(gait, phase, side));
            rows.push(format!("contact,{gait:?},{side},{}", csv(weights)));
        }
    }
    for gait in GAITS {
        for side in 0..2 {
            for mud in [0.0, 0.37, 1.0, 1.5, -0.2] {
                let lifts = phases().map(|phase| adapter::lift(gait, phase, side, mud));
                rows.push(format!("lift,{gait:?},{side},{mud},{}", csv(lifts)));
            }
        }
    }
}

type Solver = fn(Vec3, Vec3, Vec3, Vec3, Vec3) -> Option<(Quat, Quat)>;

struct Limb {
    name: &'static str,
    hip: Vec3,
    knee: Vec3,
    ankle: Vec3,
}

/// The two-bone solver's rows: `feet.rs`'s own leg, a straight one, one folded
/// flat and one whose knee is its hip, each against targets in reach, out of
/// reach and not numbers, then 200 seeded legs.
fn solver_rows(rows: &mut Vec<String>, section: &str, solver: Solver) {
    let limbs = [
        Limb {
            name: "bent",
            hip: Vec3::new(0.0, 0.9, 0.0),
            knee: Vec3::new(0.0, 0.52, 0.15),
            ankle: Vec3::new(0.0, 0.15, 0.0),
        },
        Limb {
            name: "straight",
            hip: Vec3::new(0.0, 0.9, 0.0),
            knee: Vec3::new(0.0, 0.5, 0.0),
            ankle: Vec3::new(0.0, 0.1, 0.0),
        },
        Limb {
            name: "folded",
            hip: Vec3::new(0.0, 0.5, 0.0),
            knee: Vec3::new(0.0, 0.1, 0.0),
            ankle: Vec3::new(0.0, 0.5, 0.0),
        },
        Limb {
            name: "hip-knee",
            hip: Vec3::new(0.0, 0.9, 0.0),
            knee: Vec3::new(0.0, 0.9, 0.0),
            ankle: Vec3::new(0.0, 0.15, 0.0),
        },
    ];
    let targets = [
        Vec3::new(0.0, 0.18, 0.04),
        Vec3::new(0.0, -4.0, 0.0),
        Vec3::new(0.0, 0.9, 0.0),
        Vec3::new(0.0, 2.0, 0.0),
        Vec3::NAN,
    ];
    for limb in &limbs {
        let forwards = [
            Vec3::Z,
            Vec3::NEG_Z,
            Vec3::Y,
            // Parallel to the leg.
            limb.ankle - limb.hip,
        ];
        for (t, target) in targets.into_iter().enumerate() {
            for (f, forward) in forwards.into_iter().enumerate() {
                let result = solver(limb.hip, limb.knee, limb.ankle, target, forward);
                rows.push(format!("{section},{},{t},{f},{}", limb.name, turns(result)));
            }
        }
    }
    let mut rng = Xorshift(SEED);
    for index in 0..200 {
        let hip = rng.offset(1.0);
        let knee = rng.offset(1.0);
        let ankle = rng.offset(1.0);
        let target = ankle + rng.offset(0.5);
        let (x, z) = (rng.signed(), rng.signed());
        let forward = Vec3::new(x, 0.0, z).normalize_or_zero();
        let result = solver(hip, knee, ankle, target, forward);
        rows.push(format!("{section},seeded,{index},{}", turns(result)));
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Variant {
    Prone,
    NoRightShin,
    ModelThreeMetresAbove,
    SecondLeftFoot,
    SuffixedThigh,
}

/// The prone fixture of `feet.rs`'s binding test, with a hips bone, and one
/// way to break it. Returns the world, the model and every entity in spawn
/// order.
fn bind_world(variant: Variant) -> (World, Entity, Vec<Entity>) {
    let mut world = World::new();
    let owner = world.spawn(Transform::default()).id();
    let model = world
        .spawn((
            StalkerModel {
                player: owner,
                pitch: 1.0,
            },
            Transform::from_xyz(0.0, 0.22, 0.0)
                .with_rotation(Quat::from_rotation_x(1.0))
                .with_scale(Vec3::splat(1.84)),
            ChildOf(owner),
        ))
        .id();
    let hips = world
        .spawn((Name::new("hips"), Transform::default(), ChildOf(model)))
        .id();
    let mut spawned = vec![owner, model, hips];
    // The feet 3 m under the model: no sole fits.
    let height = if variant == Variant::ModelThreeMetresAbove {
        0.8 - 3.0
    } else {
        0.8
    };
    let mut left_foot = model;
    for (side, x) in [("L", 0.15), ("R", -0.15)] {
        let thigh = world
            .spawn((Transform::from_xyz(x, height, 0.0), ChildOf(model)))
            .id();
        let shin = world
            .spawn((Transform::from_xyz(0.0, -0.3, 0.16), ChildOf(thigh)))
            .id();
        let foot = world
            .spawn((Transform::from_xyz(0.0, -0.3, -0.16), ChildOf(shin)))
            .id();
        for (entity, part) in [(thigh, "thigh"), (shin, "shin"), (foot, "foot")] {
            if variant == Variant::NoRightShin && part == "shin" && side == "R" {
                continue;
            }
            world
                .entity_mut(entity)
                .insert(Name::new(format!("{part}.{side}")));
        }
        spawned.extend([thigh, shin, foot]);
        if side == "L" {
            left_foot = foot;
        }
    }
    let extra = match variant {
        Variant::SecondLeftFoot => {
            Some(("foot.L", left_foot, Transform::from_xyz(0.0, -0.02, 0.0)))
        }
        Variant::SuffixedThigh => Some(("thigh.L.001", model, Transform::default())),
        _ => None,
    };
    if let Some((name, parent, transform)) = extra {
        spawned.push(
            world
                .spawn((Name::new(name), transform, ChildOf(parent)))
                .id(),
        );
    }
    (world, model, spawned)
}

fn bind_rows(rows: &mut Vec<String>) {
    for (label, variant) in [
        ("prone", Variant::Prone),
        ("no-right-shin", Variant::NoRightShin),
        ("model-3m-above", Variant::ModelThreeMetresAbove),
        ("second-left-foot", Variant::SecondLeftFoot),
        ("suffixed-thigh", Variant::SuffixedThigh),
    ] {
        let (mut world, model, spawned) = bind_world(variant);
        let Some((hips, legs, soles)) = adapter::bind(&mut world, model) else {
            rows.push(format!("bind,{label},-"));
            continue;
        };
        let legs: Vec<String> = legs
            .iter()
            .zip(soles)
            .map(|(parts, sole)| {
                let parts = parts.map(|part| ordinal(&spawned, part));
                format!("{} {} {} {sole}", parts[0], parts[1], parts[2])
            })
            .collect();
        let hips = hips.map_or_else(|| "-".to_owned(), |hips| ordinal(&spawned, hips));
        rows.push(format!("bind,{label},{hips},{}", legs.join(",")));
    }
}

struct FrameRow {
    scenario: &'static str,
    frame: usize,
    bones: [Transform; 8],
    ankles: [Vec3; 2],
}

/// Runs `frames` updates, the owner stepping `step` metres along its heading
/// before each (a walking foot needs ground to cross, and the platform under
/// the fixture is 1 m in radius), and the death clock, when `dying`, reading the
/// seconds since the stage began.
fn run_frames(
    fixture: &mut Fixture,
    rows: &mut Vec<FrameRow>,
    scenario: &'static str,
    frames: usize,
    step: f32,
    dying: bool,
) {
    for k in 0..frames {
        let world = fixture.app.world_mut();
        world
            .get_mut::<Transform>(fixture.owner)
            .expect("owner")
            .translation
            .z += step;
        if dying {
            world.resource_mut::<DeathClock>().0 = k as f32 / 60.0;
        }
        fixture.tick(1);
        rows.push(FrameRow {
            scenario,
            frame: rows.len() + 1,
            bones: fixture.transforms(),
            ankles: [
                fixture.foot(fixture.left[2]),
                fixture.foot(fixture.right[2]),
            ],
        });
    }
}

/// Both frame scripts: the long one, then a rig that was built before its clip
/// ran, walking.
fn frame_rows() -> Vec<FrameRow> {
    let mut rows = Vec::new();
    let mut fixture = Fixture::new();
    run_frames(&mut fixture, &mut rows, "walk", 60, 0.01, false);
    fixture.gait(Gait::Idle);
    run_frames(&mut fixture, &mut rows, "idle", 30, 0.0, false);
    fixture.gait(Gait::Walk);
    run_frames(&mut fixture, &mut rows, "walk-again", 20, -0.015, false);
    fixture.phase(InGamePhase::Paused);
    run_frames(&mut fixture, &mut rows, "paused", 10, 0.0, false);
    fixture.phase(InGamePhase::Running);
    run_frames(&mut fixture, &mut rows, "running", 10, 0.0, false);
    let graph = fixture
        .app
        .world()
        .get::<AnimationGraphHandle>(fixture.animator)
        .cloned()
        .expect("the animator's graph");
    fixture.cull();
    run_frames(&mut fixture, &mut rows, "culled", 10, 0.0, false);
    fixture
        .app
        .world_mut()
        .entity_mut(fixture.animator)
        .insert(graph);
    run_frames(&mut fixture, &mut rows, "graph-back", 10, 0.0, false);
    fixture.gait(Gait::CrouchWalk);
    run_frames(&mut fixture, &mut rows, "crouch-walk", 20, 0.01, false);
    fixture.gait(Gait::Run);
    run_frames(&mut fixture, &mut rows, "run", 20, 0.015, false);
    fixture.gait(Gait::Idle);
    run_frames(&mut fixture, &mut rows, "idle-again", 20, 0.0, false);
    fixture.start_slump();
    run_frames(&mut fixture, &mut rows, "slump", 90, 0.0, true);

    let mut early_rows = Vec::new();
    let mut early = Fixture::with_early_rig(true);
    run_frames(&mut early, &mut early_rows, "early-walk", 30, 0.01, false);
    rows.extend(early_rows);
    rows
}

fn frame_text(row: &FrameRow) -> String {
    let mut fields = vec![row.scenario.to_owned(), row.frame.to_string()];
    fields.extend(row.bones.iter().map(|bone| {
        format!(
            "{} {} {}",
            vec3(bone.translation),
            quat(bone.rotation),
            vec3(bone.scale)
        )
    }));
    fields.extend(row.ankles.iter().map(|ankle| vec3(*ankle)));
    format!("frames,{}", fields.join(","))
}

fn death_rows(rows: &mut Vec<String>) {
    for motion in DeathMotion::ALL {
        let steps = ((motion.length() + 0.5) / 0.05).round() as u32;
        for step in 0..=steps {
            let t = step as f32 * 0.05;
            let posed = pose(motion, t);
            let bones: Vec<String> = BoneRole::ALL
                .iter()
                .map(|&role| quat(posed.bone(role)))
                .collect();
            rows.push(format!(
                "death,{motion:?},{t},{},{},{},{}",
                vec3(posed.offset),
                quat(posed.turn),
                vec3(posed.scale),
                bones.join(",")
            ));
        }
    }
    // Every motion on a standing and on a lying base.
    let mut rng = Xorshift(SEED);
    for index in 0..20 {
        let motion = DeathMotion::ALL[index % 8];
        let lying = (index / 8) % 2 == 1;
        let posed = pose(motion, rng.unit() * motion.length());
        let turn = if lying {
            let (tilt, yaw) = (rng.unit(), rng.signed());
            Quat::from_xyzw(0.8 + 0.2 * tilt, 0.1 * yaw, 0.0, 0.5).normalize()
        } else {
            let (yaw, weight) = (rng.signed(), rng.unit());
            Quat::from_xyzw(0.0, yaw, 0.0, 1.0 + weight).normalize()
        };
        let base = Transform {
            translation: rng.offset(3.0),
            rotation: turn,
            scale: Vec3::splat(1.0 + rng.unit()),
        };
        let frame = Quat::from_xyzw(0.0, rng.signed(), 0.0, 1.0).normalize();
        let root = posed_root(&base, &posed, motion, frame);
        let role = BoneRole::ALL[index % BoneRole::COUNT];
        let bone = posed_bone(frame, rng.rotation(), posed.bone(role));
        rows.push(format!(
            "death,posed,{index},{motion:?},{lying},{},{},{},{role:?},{}",
            vec3(root.translation),
            quat(root.rotation),
            vec3(root.scale),
            quat(bone)
        ));
    }
}

/// A far model's player, which copies its leader's.
#[derive(Component)]
struct CopyOf(Entity);

/// The townsfolk's rule: a seen copy keeps its leader running.
fn share_sight(copies: Query<(Entity, &CopyOf)>, mut rigs: ResMut<adapter::SeenRigs>) {
    for (copy, &CopyOf(leader)) in &copies {
        if adapter::is_seen(&rigs, copy) {
            adapter::mark_seen(&mut rigs, leader);
        }
    }
}

/// What a player's graph is after one update: `None` while it is lent aside,
/// else whether it is the graph the player began with.
struct RigRow {
    update: usize,
    player: &'static str,
    graph: Option<bool>,
}

fn spawn_player(app: &mut App) -> (Entity, AssetId<AnimationGraph>) {
    let world = app.world_mut();
    let graph = world
        .resource_mut::<Assets<AnimationGraph>>()
        .add(AnimationGraph::new());
    let id = graph.id();
    let player = world
        .spawn((AnimationPlayer::default(), AnimationGraphHandle(graph)))
        .id();
    (player, id)
}

/// A skinned mesh on one bone of `player`.
fn spawn_mesh(app: &mut App, player: Entity, sight: ViewVisibility) -> Entity {
    let world = app.world_mut();
    let bone = world.spawn(AnimatedBy(player)).id();
    world
        .spawn((
            SkinnedMesh {
                inverse_bindposes: Handle::default(),
                joints: vec![bone],
            },
            sight,
        ))
        .id()
}

fn show(app: &mut App, mesh: Entity, sight: ViewVisibility) {
    *app.world_mut()
        .get_mut::<ViewVisibility>(mesh)
        .expect("a mesh's sight") = sight;
}

/// Six players over twelve updates, a change before some of them:
/// - `hidden`: its mesh unseen, until the mesh is despawned (update 7);
/// - `seen`: its mesh unseen at updates 3 and 4;
/// - `two-meshes`: one seen mesh and one unseen; the seen one hides at update 5
///   and the other shows at update 9;
/// - `leader` and `far-copy`: the copy's mesh is seen and the leader's is not;
///   the copy hides at update 8 and shows at update 11;
/// - `no-mesh`: no mesh is known to belong to it.
fn rig_rows() -> Vec<RigRow> {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default()))
        .init_asset::<AnimationGraph>();
    adapter::install_rigs(&mut app, share_sight);

    let names = [
        "hidden",
        "seen",
        "two-meshes",
        "leader",
        "far-copy",
        "no-mesh",
    ];
    let (players, graphs): (Vec<Entity>, Vec<AssetId<AnimationGraph>>) =
        names.iter().map(|_| spawn_player(&mut app)).unzip();
    let hidden_mesh = spawn_mesh(&mut app, players[0], ViewVisibility::HIDDEN);
    let seen_mesh = spawn_mesh(&mut app, players[1], ViewVisibility::VISIBLE);
    spawn_mesh(&mut app, players[2], ViewVisibility::HIDDEN);
    let second_mesh = spawn_mesh(&mut app, players[2], ViewVisibility::VISIBLE);
    spawn_mesh(&mut app, players[3], ViewVisibility::HIDDEN);
    let copy_mesh = spawn_mesh(&mut app, players[4], ViewVisibility::VISIBLE);
    app.world_mut()
        .entity_mut(players[4])
        .insert(CopyOf(players[3]));

    let mut rows = Vec::new();
    for update in 1..=12 {
        match update {
            3 => show(&mut app, seen_mesh, ViewVisibility::HIDDEN),
            5 => {
                show(&mut app, seen_mesh, ViewVisibility::VISIBLE);
                show(&mut app, second_mesh, ViewVisibility::HIDDEN);
            }
            7 => app.world_mut().entity_mut(hidden_mesh).despawn(),
            8 => show(&mut app, copy_mesh, ViewVisibility::HIDDEN),
            9 => show(&mut app, second_mesh, ViewVisibility::VISIBLE),
            11 => show(&mut app, copy_mesh, ViewVisibility::VISIBLE),
            _ => {}
        }
        app.update();
        for ((player, name), original) in players.iter().zip(names).zip(&graphs) {
            let graph = app
                .world()
                .entity(*player)
                .get::<AnimationGraphHandle>()
                .map(|graph| graph.0.id() == *original);
            rows.push(RigRow {
                update,
                player: name,
                graph,
            });
        }
    }
    rows
}

fn rig_text(row: &RigRow) -> String {
    let graph = match row.graph {
        None => "-",
        Some(true) => "own",
        Some(false) => "other",
    };
    format!("rigs,{},{},{graph}", row.update, row.player)
}

fn trace() -> Vec<String> {
    let mut rows = Vec::new();
    role_rows(&mut rows);
    stride_rows(&mut rows);
    curve_rows(&mut rows);
    solver_rows(&mut rows, "solve", adapter::solve);
    solver_rows(&mut rows, "bounded", adapter::bounded);
    bind_rows(&mut rows);
    rows.extend(frame_rows().iter().map(frame_text));
    death_rows(&mut rows);
    rows.extend(rig_rows().iter().map(rig_text));
    rows
}

/// Prints the fixture, each line marked for the controller's `grep`, then how
/// many rows each section has.
#[test]
#[ignore = "records the fixture; the controller runs it"]
fn record_anim_trace() {
    let rows = trace();
    // The harness may have left its own words on the line.
    println!();
    for row in &rows {
        println!("TRACE anim {row}");
    }
    let mut counts: Vec<(&str, usize)> = Vec::new();
    for row in &rows {
        let section = row.split(',').next().unwrap_or_default();
        match counts.last_mut() {
            Some((last, count)) if *last == section => *count += 1,
            _ => counts.push((section, 1)),
        }
    }
    for (section, count) in counts {
        println!("ROWS anim {section} {count}");
    }
}

/// The first row that differs, naming its section and its place in it.
fn first_difference(rows: &[String], recorded: &[&str]) -> Option<String> {
    let place = |index: usize, row: &str| {
        let section = row.split(',').next().unwrap_or_default().to_owned();
        let before = recorded
            .iter()
            .take(index)
            .filter(|earlier| earlier.split(',').next() == Some(section.as_str()))
            .count();
        format!("section {section}, row {} (line {})", before + 1, index + 1)
    };
    for (index, (now, then)) in rows.iter().zip(recorded).enumerate() {
        if now != then {
            return Some(format!(
                "{}:\n now  {now}\n then {then}",
                place(index, then)
            ));
        }
    }
    (rows.len() != recorded.len()).then(|| {
        format!(
            "row count: {} now, {} recorded; the first extra row is in {}",
            rows.len(),
            recorded.len(),
            place(
                rows.len().min(recorded.len()),
                recorded
                    .get(rows.len())
                    .copied()
                    .unwrap_or_else(|| rows.get(recorded.len()).map_or("", String::as_str))
            )
        )
    })
}

/// Today's animation maths against the committed recording, line for line.
#[test]
fn anim_trace_matches_the_fixture() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/anim_trace.csv");
    let text = std::fs::read_to_string(path).unwrap_or_else(|error| {
        panic!(
            "no animation trace at {path} ({error}). Record it with:\n\
             pwq test --single \"golden baseline before the gt_anim swap\" --nocapture \
             --ignored record_anim_trace"
        )
    });
    let recorded: Vec<&str> = text.lines().collect();
    if let Some(difference) = first_difference(&trace(), &recorded) {
        panic!("{path}: {difference}");
    }
}

/// The recording only means something if the same code writes the same rows.
#[test]
fn anim_trace_is_deterministic() {
    let (first, second) = (trace(), trace());
    let recorded: Vec<&str> = second.iter().map(String::as_str).collect();
    if let Some(difference) = first_difference(&first, &recorded) {
        panic!("two runs differ: {difference}");
    }
}

/// The scripts reach what they script, so a trace that matches is a trace of
/// something.
#[test]
fn the_anim_script_reaches_what_it_scripts() {
    let rows = frame_rows();
    let stage = |scenario: &str| -> Vec<&FrameRow> {
        rows.iter().filter(|row| row.scenario == scenario).collect()
    };
    let (walk, idle) = (stage("walk"), stage("idle"));
    assert_eq!(walk.len(), 60);
    assert!(
        walk[0].ankles[0].distance(walk[59].ankles[0]) > 0.2,
        "a walking foot crossed no ground"
    );
    for (last, before) in idle[29].ankles.iter().zip(idle[28].ankles) {
        assert!(last.distance(before) < 1e-3, "an idle foot still moves");
    }

    let (walking, paused) = (stage("walk-again"), stage("paused"));
    let before_pause = walking.last().expect("walking frames");
    assert_eq!(paused.len(), 10);
    for row in &paused {
        same_pose(row.bones, before_pause.bones);
    }

    let (running, culled) = (stage("running"), stage("culled"));
    let before_cull = running.last().expect("running frames");
    assert_eq!(culled.len(), 10);
    for row in &culled {
        same_pose(row.bones, before_cull.bones);
    }
    assert_eq!(stage("graph-back").len(), 10);

    let slump = stage("slump");
    assert_eq!(slump.len(), 90);
    assert_ne!(
        slump[89].bones, slump[0].bones,
        "the slump never moved a bone"
    );
    assert_eq!(stage("early-walk").len(), 30);

    // One letter per update: R running, F frozen.
    let rigs = rig_rows();
    let history = |player: &str| -> String {
        rigs.iter()
            .filter(|row| row.player == player)
            .map(|row| match row.graph {
                None => 'F',
                Some(true) => 'R',
                Some(false) => '?',
            })
            .collect()
    };
    assert_eq!(
        history("hidden"),
        "FFFFFFRRRRRR",
        "its mesh goes at update 7"
    );
    assert_eq!(history("seen"), "RRFFRRRRRRRR");
    assert_eq!(history("two-meshes"), "RRRRFFFFRRRR");
    assert_eq!(
        history("leader"),
        "RRRRRRRFFFRR",
        "kept by its copy until 8"
    );
    assert_eq!(history("far-copy"), "RRRRRRRFFFRR");
    assert_eq!(history("no-mesh"), "RRRRRRRRRRRR");
}
