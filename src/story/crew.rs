//! Kirill Panov and Tender, Red's crew on Chapter 1's run. They wait by the
//! galosh in the yard and ride its deck; at the Garage Kirill climbs down and
//! follows Red step for step, comes round the full empty by way of the
//! canisters (and the cobweb above them) to lift it, and carries it with him.
//! They share the townsfolk's rigged models and clips. No collider: they ride
//! the deck and walk at Red's elbow, where a body would only jam the two.
//! Both are `Mortal`: an anomaly that takes either fails the run, which the
//! respawn after the death splash starts over from the yard.

use std::time::Duration;

use bevy::ecs::schedule::ScheduleConfigs;
use bevy::ecs::system::ScheduleSystem;
use bevy::prelude::*;
use bevy::world_serialization::WorldInstanceReady;

use super::{BERTH, Chapter, ChapterGalosh, ChapterGaloshRider, Stage, StoryRoot, scene};
use crate::assets::{PreloadedAssets, TOWNSFOLK};
use crate::player::{DECK, DeathRig, Dying, Gait, Mortal, Player, Rig, Stride, Who};
use crate::world::{Describe, InstitutePass, Place, Terrain};
use crate::zone::inventory::Helper;
use crate::zone::{Brushes, garage};

const MODEL_SCALE: f32 = 1.84;
/// The townsfolk rigs' clip indices.
const IDLE_CLIP: usize = 1;
const WALK_CLIP: usize = 4;
const BLEND: Duration = Duration::from_millis(300);
const WALK_SPEED: f32 = 1.6;
/// Kirill quickens, up to this, to keep his place at Red's elbow.
const CATCH_UP_SPEED: f32 = 4.0;
/// Lifting, Kirill steps round the empty slowly, his eyes on it, and so
/// backs into the cobweb by the canisters without seeing it.
const STEP_SPEED: f32 = 0.7;
/// How far behind Red Kirill keeps on foot, and how far apart they carry.
const FOLLOW: f32 = 2.0;
const CARRY_SPAN: f32 = 1.4;
const ARRIVED: f32 = 0.15;
/// How wide Kirill steps round the full empty.
const ROUND_EMPTY: f32 = 1.0;
/// Where the crew rides the galosh's deck: Kirill at the controls, Tender
/// sitting it out astern, in spots relative to the hull.
const KIRILL_SEAT: Vec3 = Vec3::new(-0.3, DECK, 1.0);
const TENDER_SEAT: Vec3 = Vec3::new(0.3, DECK, -1.9);

/// A crew mate helps lift what a stalker cannot lift alone. The crew goes
/// into the Zone on Institute business, so the cordon lets them be.
#[derive(Component)]
#[require(Helper, InstitutePass)]
pub(crate) struct Kirill;

#[derive(Component)]
#[require(Helper, InstitutePass)]
pub(crate) struct Tender;

/// A crew member on foot: where they walk to next.
#[derive(Component, Default)]
pub(crate) struct Walker {
    path: Vec<Vec2>,
    walking: bool,
    /// How fast they walk now, in m/s; the walk clip keeps step with it.
    pace: f32,
}

impl Walker {
    /// At the end of their path.
    pub(crate) fn arrived(&self) -> bool {
        self.path.is_empty()
    }
}

/// Each crew member's animation graph, idle and walk nodes: Kirill first.
#[derive(Resource)]
pub(super) struct CrewLooks([(Handle<AnimationGraph>, [AnimationNodeIndex; 2]); 2]);

/// The animation player in a crew member's model.
#[derive(Component)]
pub(super) struct CrewAnimator {
    owner: Entity,
    look: usize,
    walking: bool,
}

/// Which look a crew member's model uses: the scientist for Kirill, the
/// factory worker's overalls for the lab assistant.
const MODELS: [usize; 2] = [0, 1];

pub(super) fn preload_crew(
    mut commands: Commands,
    server: Res<AssetServer>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
    mut preloaded: ResMut<PreloadedAssets>,
) {
    let looks = MODELS.map(|model| {
        let path = TOWNSFOLK[model];
        let clips = [IDLE_CLIP, WALK_CLIP]
            .map(|i| server.load::<AnimationClip>(GltfAssetLabel::Animation(i).from_asset(path)));
        preloaded
            .0
            .extend(clips.iter().cloned().map(Handle::untyped));
        let (graph, nodes) = AnimationGraph::from_clips(clips);
        (graphs.add(graph), [nodes[0], nodes[1]])
    });
    commands.insert_resource(CrewLooks(looks));
}

pub(super) fn spawn_crew(
    mut commands: Commands,
    server: Res<AssetServer>,
    terrain: Res<Terrain>,
    roots: Query<Entity, With<StoryRoot>>,
) {
    let Ok(root) = roots.single() else {
        return;
    };
    for look in 0..2 {
        let at = waiting_spot(look);
        let scene = GltfAssetLabel::Scene(0).from_asset(TOWNSFOLK[MODELS[look]]);
        let mut member = commands.spawn((
            Walker::default(),
            Stride::default(),
            Transform::from_translation(at.extend(terrain.mesh_height_at(at)).xzy())
                .with_rotation(Quat::from_rotation_y(FRAC_PI_2_EAST)),
            Visibility::default(),
            ChildOf(root),
        ));
        if look == 0 {
            member.insert((
                Kirill,
                Mortal(Who::Kirill),
                Brushes,
                describe(Place::Kirill),
            ));
        } else {
            member.insert((Tender, Mortal(Who::Tender), describe(Place::Tender)));
        }
        member.with_children(|member| {
            member
                .spawn((
                    DeathRig::new(Rig::TOWNSFOLK[MODELS[look]]),
                    Transform::from_scale(Vec3::splat(MODEL_SCALE)),
                    WorldAssetRoot(server.load(scene)),
                ))
                .observe(attach_crew_animator);
        });
    }
}

/// Facing east, toward the galosh from its west side.
const FRAC_PI_2_EAST: f32 = std::f32::consts::FRAC_PI_2;

fn describe(place: Place) -> Describe {
    Describe {
        place,
        radius: 0.45,
        height: 1.9,
    }
}

/// Where each waits in the yard, beside the galosh's west side.
fn waiting_spot(look: usize) -> Vec2 {
    BERTH + Vec2::new(-2.6, if look == 0 { 1.2 } else { -1.4 })
}

fn attach_crew_animator(
    ready: On<WorldInstanceReady>,
    mut commands: Commands,
    looks: Res<CrewLooks>,
    models: Query<&ChildOf>,
    kirill: Query<(), With<Kirill>>,
    children: Query<&Children>,
    mut players: Query<&mut AnimationPlayer>,
) {
    let Ok(parent) = models.get(ready.entity) else {
        return;
    };
    let owner = parent.parent();
    let look = if kirill.contains(owner) { 0 } else { 1 };
    let (graph, [idle, _]) = &looks.0[look];
    for entity in children.iter_descendants(ready.entity) {
        let Ok(mut player) = players.get_mut(entity) else {
            continue;
        };
        let mut transitions = AnimationTransitions::new();
        transitions
            .play(&mut player, *idle, Duration::ZERO)
            .repeat();
        commands.entity(entity).insert((
            AnimationGraphHandle(graph.clone()),
            transitions,
            CrewAnimator {
                owner,
                look,
                walking: false,
            },
        ));
    }
}

/// Cross-fades each crew member between standing and walking.
pub(super) fn animate_crew(
    looks: Res<CrewLooks>,
    walkers: Query<&Walker>,
    mut animators: Query<(
        &mut CrewAnimator,
        &mut AnimationPlayer,
        &mut AnimationTransitions,
    )>,
) {
    for (mut animator, mut player, mut transitions) in &mut animators {
        let walker = walkers.get(animator.owner).ok();
        let walking = walker.is_some_and(|walker| walker.walking);
        let [idle, walk] = looks.0[animator.look].1;
        if walking != animator.walking {
            transitions
                .play(&mut player, if walking { walk } else { idle }, BLEND)
                .repeat();
            animator.walking = walking;
        }
        if let (Some(walker), Some(stride)) = (walker, player.animation_mut(walk)) {
            stride.set_speed(walker.pace / WALK_SPEED);
        }
    }
}

/// Where Kirill heads on foot in the Garage stages, given Red and the empty.
fn kirill_goal(stage: Stage, kirill: Vec2, red: Vec2, entered: bool) -> Option<Vec<Vec2>> {
    let empty = garage::full_empty().xz();
    match stage {
        // Step for step, a couple of paces behind.
        Stage::Garage => Some(vec![red + (kirill - red).normalize_or(Vec2::X) * FOLLOW]),
        // Round to the empty's far side, stepping back by the canisters,
        // into the threads strung above them, which tear without a sound.
        Stage::Lifting if entered => {
            let canisters = garage::canisters().xz();
            let out = (empty - canisters).normalize_or(Vec2::X);
            // Past the empty on his own side of it, never through it.
            let side = out.perp() * (kirill - empty).dot(out.perp()).signum();
            let round = empty + side * ROUND_EMPTY;
            let web = canisters + out * scene::CANISTER_REACH;
            let across = empty + (empty - red).normalize_or(Vec2::X) * 0.9;
            Some(vec![round, web, across])
        }
        Stage::Carry => Some(vec![
            red + (kirill - red).normalize_or(Vec2::X) * CARRY_SPAN,
        ]),
        _ => None,
    }
}

/// A crew member still on their feet: a dying one is left to the death motion.
type Standing<F> = (F, Without<Dying>);
/// A crew member as the deck poses them: their pose, visibility and whether
/// they are Kirill (whose look and seat differ from Tender's).
type Seat<'a> = (&'a mut Transform, &'a mut Visibility, Has<Kirill>);

/// A crew member as the seat note reads them: who they are, which look is
/// theirs, and whether they already ride the deck.
type Seats<'w, 's> =
    Query<'w, 's, (Entity, Has<Kirill>, Has<ChapterGaloshRider>), (With<Walker>, Without<Dying>)>;

/// Where `stage` seats this crew member: on the galosh's deck, at a spot
/// relative to the hull, or on foot (`None`). The stage alone decides, so the
/// walk, the deck's pose and the anomalies' seat note all agree on it.
pub(crate) fn crew_seat(stage: Stage, kirill: bool) -> Option<Vec3> {
    match stage {
        // Waiting in the yard, home after it, or done: nobody rides the deck.
        Stage::Briefing | Stage::Done => None,
        Stage::Garage | Stage::Lifting | Stage::Carry if kirill => None,
        _ if kirill => Some(KIRILL_SEAT),
        _ => Some(TENDER_SEAT),
    }
}

/// The crew's `Update` systems in the order the hazards' judge needs them:
/// the stage notes who rides the deck, then the walk steps whoever is on foot,
/// both before the judge reads them that same frame.
pub(crate) fn walk_systems() -> ScheduleConfigs<ScheduleSystem> {
    (note_crew_seats, walk_crew).chain()
}

/// Notes who rides the galosh's deck before the walk and the anomalies' judge
/// read it: the stage decides the seats, and `walk_crew` steps a crew member
/// off in the same frame that stage lets them walk, so the marker cannot wait
/// for `seat_crew`'s PostUpdate pose. The same-frame remark holds for a
/// companion who sits down as the stage turns: they are spared from that
/// frame, not the next.
pub(crate) fn note_crew_seats(
    mut commands: Commands,
    chapter: Res<Chapter>,
    galoshes: Query<(), With<ChapterGalosh>>,
    crew: Seats,
) {
    let deck = galoshes.single().is_ok();
    for (entity, kirill, seated) in &crew {
        let aboard = deck && crew_seat(chapter.stage, kirill).is_some();
        match (aboard, seated) {
            (true, false) => {
                commands.entity(entity).insert(ChapterGaloshRider);
            }
            (false, true) => {
                commands.entity(entity).remove::<ChapterGaloshRider>();
            }
            _ => {}
        }
    }
}

/// Walks Kirill where the stage wants him on foot, and keeps his `Stride`
/// (what the anomalies judge) in step. A dying Kirill walks no further.
pub(crate) fn walk_crew(
    time: Res<Time>,
    terrain: Res<Terrain>,
    chapter: Res<Chapter>,
    stalkers: Query<&Transform, (With<Player>, Without<Walker>)>,
    mut kirill: Query<(&mut Walker, &mut Transform, &mut Stride), Standing<With<Kirill>>>,
    mut planned: Local<Option<Stage>>,
) {
    let (Ok(red), Ok((mut walker, mut pose, mut stride))) =
        (stalkers.single(), kirill.single_mut())
    else {
        return;
    };
    let entered = *planned != Some(chapter.stage);
    *planned = Some(chapter.stage);
    let at = pose.translation.xz();
    match kirill_goal(chapter.stage, at, red.translation.xz(), entered) {
        Some(path) => walker.path = path,
        // A stage with nowhere to walk (aboard, or after a restart) stands him still.
        None if entered => walker.path.clear(),
        None => {}
    }
    let Some(&next) = walker.path.first() else {
        walker.walking = false;
        stride.0 = Gait::Idle;
        return;
    };
    let offset = next - at;
    walker.pace = if chapter.stage == Stage::Lifting {
        STEP_SPEED
    } else {
        (offset.length() * 1.2).clamp(WALK_SPEED, CATCH_UP_SPEED)
    };
    let step = walker.pace * time.delta_secs();
    walker.walking = offset.length() > ARRIVED;
    stride.0 = if walker.walking {
        Gait::Walk
    } else {
        Gait::Idle
    };
    if !walker.walking {
        walker.path.remove(0);
        return;
    }
    let moved = at + offset.clamp_length_max(step);
    let floor = terrain.mesh_height_at(moved).max(garage_floor(moved));
    pose.translation = moved.extend(floor).xzy();
    pose.rotation = Quat::from_rotation_y(offset.x.atan2(offset.y));
}

/// The Garage's floor slab, under its roof and apron; far below elsewhere.
fn garage_floor(at: Vec2) -> f32 {
    let slab = garage::full_empty();
    if at.distance(slab.xz()) < 25.0 {
        slab.y
    } else {
        f32::NEG_INFINITY
    }
}

/// Poses the crew on the galosh's deck while it carries them, keeps them
/// waiting in the yard before the run, and sees them home after it. Who rides
/// the deck is noted earlier in the frame (`note_crew_seats`); this poses
/// them before the transforms propagate, so the deck's motion shows at once.
pub(crate) fn seat_crew(
    chapter: Res<Chapter>,
    terrain: Res<Terrain>,
    galoshes: Query<&Transform, (With<ChapterGalosh>, Without<Walker>)>,
    mut crew: Query<Seat, Standing<With<Walker>>>,
) {
    let Ok(galosh) = galoshes.single() else {
        return;
    };
    for (mut pose, mut shown, kirill) in &mut crew {
        if chapter.stage == Stage::Briefing {
            let at = waiting_spot(if kirill { 0 } else { 1 });
            *pose = Transform::from_translation(at.extend(terrain.mesh_height_at(at)).xzy())
                .with_rotation(Quat::from_rotation_y(FRAC_PI_2_EAST));
        }
        if let Some(seat) = crew_seat(chapter.stage, kirill) {
            pose.translation = galosh.transform_point(seat);
            pose.rotation = galosh.rotation;
        }
        shown.set_if_neq(if chapter.done() {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_crew_is_on_institute_business() {
        let mut world = World::new();
        for member in [world.spawn(Kirill).id(), world.spawn(Tender).id()] {
            assert!(world.get::<InstitutePass>(member).is_some());
        }
    }

    #[test]
    fn the_heat_protection_follows_the_chapter_crew_seats() {
        let mut world = World::new();
        world.insert_resource(Terrain::new());
        world.init_resource::<Chapter>();
        let galosh = world.spawn((ChapterGalosh, Transform::default())).id();
        let kirill = world
            .spawn((
                Kirill,
                Walker::default(),
                Transform::default(),
                Visibility::Inherited,
            ))
            .id();
        let tender = world
            .spawn((
                Tender,
                Walker::default(),
                Transform::default(),
                Visibility::Inherited,
            ))
            .id();

        world.run_system_cached(note_crew_seats).unwrap();
        assert!(world.get::<ChapterGaloshRider>(kirill).is_none());
        assert!(world.get::<ChapterGaloshRider>(tender).is_none());

        world.resource_mut::<Chapter>().stage = Stage::Outbound;
        world.run_system_cached(note_crew_seats).unwrap();
        assert!(world.get::<ChapterGaloshRider>(kirill).is_some());
        assert!(world.get::<ChapterGaloshRider>(tender).is_some());

        world.resource_mut::<Chapter>().stage = Stage::Garage;
        world.run_system_cached(note_crew_seats).unwrap();
        assert!(world.get::<ChapterGaloshRider>(kirill).is_none());
        assert!(world.get::<ChapterGaloshRider>(tender).is_some());

        world.despawn(galosh);
        world.run_system_cached(note_crew_seats).unwrap();
        assert!(world.get::<ChapterGaloshRider>(tender).is_none());
    }

    #[test]
    // The pose and the seat are one decision: `seat_crew` puts each companion
    // where `crew_seat` says the stage seats them, and no further changes.
    // The hull sails between readings, so a companion who merely stayed put
    // cannot pass for one the deck carried.
    fn the_deck_s_pose_follows_the_same_stage_seats() {
        let mut world = World::new();
        world.insert_resource(Terrain::new());
        world.init_resource::<Chapter>();
        let galosh = world.spawn((ChapterGalosh, Transform::default())).id();
        let kirill = world
            .spawn((
                Kirill,
                Walker::default(),
                Transform::default(),
                Visibility::Inherited,
            ))
            .id();
        let tender = world
            .spawn((
                Tender,
                Walker::default(),
                Transform::default(),
                Visibility::Inherited,
            ))
            .id();
        let at = |world: &World, entity| {
            world
                .get::<Transform>(entity)
                .map(|pose| pose.translation)
                .unwrap_or_default()
        };
        // Where the deck's pose puts a seat with the hull where it stands.
        let seat = |world: &World, seat| {
            world
                .get::<Transform>(galosh)
                .map(|hull| hull.transform_point(seat))
                .unwrap_or_default()
        };
        // Each companion's distance from the seat the stage gives them.
        let aboard = |world: &World| {
            (
                at(world, kirill).distance(seat(world, KIRILL_SEAT)),
                at(world, tender).distance(seat(world, TENDER_SEAT)),
            )
        };
        let sail = |world: &mut World, to: Vec3| {
            world
                .get_mut::<Transform>(galosh)
                .expect("the galosh stands")
                .translation = to;
        };

        world.resource_mut::<Chapter>().stage = Stage::Outbound;
        world.run_system_cached(seat_crew).unwrap();
        let (kirill_seat, tender_seat) = aboard(&world);
        assert!(kirill_seat < 1e-4 && tender_seat < 1e-4, "both aboard");

        // The deck sails on: both riders go with it.
        let first = Vec3::new(30.0, 4.0, -12.0);
        sail(&mut world, first);
        world.run_system_cached(seat_crew).unwrap();
        let (kirill_seat, tender_seat) = aboard(&world);
        assert!(
            kirill_seat < 1e-4 && tender_seat < 1e-4,
            "both aboard, where the deck went"
        );

        // The stage lets Kirill off: he stays where the deck left him, and the
        // deck sailing on under Tender does not carry him along.
        world.resource_mut::<Chapter>().stage = Stage::Garage;
        world.run_system_cached(seat_crew).unwrap();
        let stepped_off = at(&world, kirill);
        assert!(
            stepped_off.distance(first + KIRILL_SEAT) < 1e-4,
            "Kirill stepped off where he stood: {stepped_off}"
        );
        let second = first + Vec3::new(-8.0, 1.0, 5.0);
        sail(&mut world, second);
        world.run_system_cached(seat_crew).unwrap();
        assert!(
            at(&world, kirill).distance(stepped_off) < 1e-4,
            "Kirill on foot was carried along with the deck"
        );
        let (_, tender_seat) = aboard(&world);
        assert!(
            tender_seat < 1e-4,
            "Tender still aboard, where the deck went"
        );
    }

    #[test]
    fn kirill_comes_round_the_empty_by_way_of_the_cobweb() {
        let empty = garage::full_empty().xz();
        let red = empty + Vec2::new(1.5, 0.0);
        let Some(path) = kirill_goal(Stage::Lifting, red + Vec2::Y * 2.0, red, true) else {
            panic!("a way round");
        };
        let [round, web, across] = path[..] else {
            panic!("round, by the cobweb and across: {path:?}");
        };
        assert!(
            (round.distance(empty) - ROUND_EMPTY).abs() < 1e-3,
            "round it"
        );
        let canisters = garage::canisters().xz();
        assert!(
            web.distance(canisters) < 1.5,
            "past the cobweb at {canisters}"
        );
        assert!(across.distance(empty) < 1.0, "beside the empty");
        assert!(
            across.distance(red) > empty.distance(red),
            "across from Red"
        );
        // Once on his way, he keeps to it.
        assert!(kirill_goal(Stage::Lifting, path[0], red, false).is_none());
    }

    #[test]
    fn on_foot_kirill_keeps_a_couple_of_paces_behind_red() {
        let red = Vec2::new(10.0, 0.0);
        let Some(path) = kirill_goal(Stage::Garage, Vec2::ZERO, red, false) else {
            panic!("following");
        };
        assert!((path[0].distance(red) - FOLLOW).abs() < 1e-4);
    }

    #[test]
    // Kirill is as mortal as anyone; his authored walk round the full empty
    // must not lead him into the Garage's jelly pit, or the chapter could
    // never be won.
    fn kirill_s_way_round_the_empty_keeps_out_of_the_jelly_pit() {
        let empty = garage::full_empty().xz();
        let pit = garage::jelly_pit().xz();
        let clear = crate::zone::AnomalyKind::WitchsJelly.radius() + 0.3;
        for i in 0..16 {
            let angle = i as f32 / 16.0 * std::f32::consts::TAU;
            let red = empty + Vec2::from_angle(angle) * 1.5;
            let kirill = red + Vec2::from_angle(angle + 0.8) * FOLLOW;
            let Some(path) = kirill_goal(Stage::Lifting, kirill, red, true) else {
                panic!("a way round");
            };
            let mut from = kirill;
            for to in path {
                let near = pit - from;
                let along = (to - from).normalize_or_zero();
                let t = near.dot(along).clamp(0.0, from.distance(to));
                let closest = from + along * t;
                assert!(
                    closest.distance(pit) > clear,
                    "Red at {angle:.2} rad: through the pit at {closest}"
                );
                from = to;
            }
        }
    }
}
