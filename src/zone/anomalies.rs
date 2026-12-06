//! The Zone's anomalies, after the novel: mostly invisible, each with its own
//! tell, and deadly in its own way. A fixed table places them; what each does
//! to whoever comes near is one pure rule (`effect`), so it can be tested
//! without a world. The stalker's own act reveals one: their death in it, a
//! nut, stone or other thing they threw or laid coming down in it, or their
//! passage through it (`find_passage`: on foot, or at the wheel of a moving
//! vehicle; never the cobweb). It is then `Found`: pencilled on the map and
//! kept by the save (no stakes, no hover text, no routing round it).

use std::collections::BTreeSet;

use bevy::diagnostic::FrameCount;
use bevy::ecs::schedule::ScheduleConfigs;
use bevy::ecs::system::ScheduleSystem;
use bevy::prelude::*;

use super::field::{AnomalyField, footprint_edge, footprint_offset};
use super::footprint::{self, Footprint, Shape};
use super::hulls::{HullKind, hull_of, occupant_effect};
use super::reveal::Reveal;
use super::tells::Drift;
use super::wreckage::Stranded;
use super::{ZoneRoot, chapter_four, crater_seal, garage, markers, scatter};
use crate::player::vehicle::{Carrier, Vehicle};
use crate::player::{
    Cause, Died, Driving, Galosh, Locomotion, Maimed, Mortal, Player, Respawn, Stride, Who,
};
use crate::save::LoadSave;
use crate::story::ChapterGaloshRider;
use crate::world::{Slung, Terrain, map};

/// The kinds of anomaly the Zone holds.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum AnomalyKind {
    /// Комариная плешь: a patch of crushing gravity, reaching high above it.
    MosquitoBald,
    /// Мясорубка: wrings whatever lives that walks in, then lies spent a while.
    MeatGrinder,
    /// Ведьмин студень: a colloid in low ground; blue flames over it at night.
    WitchsJelly,
    /// Жгучий пух: white fluff drifting on the wind. A suit keeps it off.
    BurningFluff,
    /// Серебристая паутина: silver threads in dim corners. Touching them seems harmless.
    SilverCobweb,
    /// Весёлый призрак: a whirl of dust over a heap of boards, then calm.
    MerryGhost,
    /// A shadow that falls toward the sun. Harmless.
    Shadow,
    /// Lilac sparks and a buzz, then a bolt into the ground.
    Lightning,
    /// Ground that scalds; the grass on it has crumbled to ash.
    HeatPatch,
    /// A ticking tremor in the air that drifts, and takes whatever moves.
    CrawlingShimmer,
}

/// How a mover stands relative to an anomaly.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Victim {
    /// From the anomaly's center, on the ground plane.
    pub offset: Vec2,
    /// Feet above the anomaly's ground.
    pub height: f32,
    /// Walking, running, crawling or flying under power.
    pub moving: bool,
    /// Lying or crawling flat.
    pub low: bool,
    /// A living body (not a vehicle without its crew's bodies in reach).
    pub living: bool,
}

/// What an anomaly is doing right now.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Phase {
    /// Spent: a meat grinder after feeding, a ghost between whirls.
    pub calm: bool,
    /// A bolt is striking this instant.
    pub striking: bool,
    /// A sleeper that has not woken: harmless for now.
    pub dormant: bool,
}

/// What it does to the victim.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Effect {
    None,
    Kill,
    /// Brushed the cobweb.
    Touch,
    /// Standing on scalding ground.
    Scorch,
    /// A leg in a witch's jelly: it goes soft.
    Maim,
    /// Lying low in a merry ghost's whirl: thrown clear, alive.
    Shove,
}

impl AnomalyKind {
    #[cfg(test)]
    pub const ALL: [Self; 10] = [
        Self::MosquitoBald,
        Self::MeatGrinder,
        Self::WitchsJelly,
        Self::BurningFluff,
        Self::SilverCobweb,
        Self::MerryGhost,
        Self::Shadow,
        Self::Lightning,
        Self::HeatPatch,
        Self::CrawlingShimmer,
    ];

    /// How far it reaches across the ground, in meters.
    pub(crate) fn radius(self) -> f32 {
        match self {
            Self::MosquitoBald => 4.5,
            Self::MeatGrinder => 3.0,
            Self::WitchsJelly => 1.6,
            Self::BurningFluff => 10.0,
            Self::SilverCobweb => 1.0,
            Self::MerryGhost => 3.5,
            Self::Shadow => 1.5,
            Self::Lightning => 4.0,
            Self::HeatPatch => 12.0,
            Self::CrawlingShimmer => 6.0,
        }
    }

    /// How high above its ground it reaches. A bald crushed a helicopter.
    pub(crate) fn reach(self) -> f32 {
        match self {
            Self::MosquitoBald => 25.0,
            Self::WitchsJelly => 0.6,
            Self::CrawlingShimmer => 8.0,
            Self::Lightning => 12.0,
            _ => 3.0,
        }
    }

    /// Its tell shows from afar (the map still waits for the stalker's own find).
    #[cfg(test)]
    pub(crate) fn obvious(self) -> bool {
        matches!(
            self,
            Self::MeatGrinder
                | Self::BurningFluff
                | Self::MerryGhost
                | Self::Shadow
                | Self::HeatPatch
        )
    }

    #[cfg(test)]
    /// Whether a stalker who knows of it keeps clear: everything that kills
    /// where it stands. The shimmer drifts, so no route can keep out of it.
    pub(crate) fn kept_out(self) -> bool {
        !matches!(
            self,
            Self::BurningFluff | Self::Shadow | Self::SilverCobweb | Self::CrawlingShimmer
        )
    }
}

/// What `kind`, covering `footprint` (a bare radius is a disc), in `phase`,
/// does to `victim`.
pub(crate) fn effect(
    kind: AnomalyKind,
    footprint: impl Into<Footprint>,
    phase: Phase,
    victim: Victim,
) -> Effect {
    let inside = footprint_edge(footprint, kind.reach(), victim.offset, victim.height) < 0.0;
    if !inside || phase.dormant {
        return Effect::None;
    }
    match kind {
        AnomalyKind::MosquitoBald => Effect::Kill,
        // It has whoever lies in it, and the galosh with its crew.
        AnomalyKind::WitchsJelly if victim.low || !victim.living => Effect::Kill,
        AnomalyKind::WitchsJelly => Effect::Maim,
        AnomalyKind::MeatGrinder if victim.living && !phase.calm => Effect::Kill,
        // A microburst throws down what stands and rolls what lies flat.
        AnomalyKind::MerryGhost if !phase.calm && victim.low => Effect::Shove,
        AnomalyKind::MerryGhost if !phase.calm => Effect::Kill,
        AnomalyKind::Lightning if phase.striking && !victim.low => Effect::Kill,
        AnomalyKind::CrawlingShimmer if victim.moving => Effect::Kill,
        AnomalyKind::SilverCobweb if victim.living => Effect::Touch,
        AnomalyKind::HeatPatch if victim.living => Effect::Scorch,
        _ => Effect::None,
    }
}

/// One anomaly in the Zone; `index` is its row in `placements`, which the
/// save keeps for the found ones; `radius` how far it reaches across the
/// ground on average, its own (baked, `footprint.rs`), and `shape` its
/// outline round that: `footprint()` is what it covers.
#[derive(Component, Clone, Copy, Debug)]
pub struct Anomaly {
    pub kind: AnomalyKind,
    pub index: u16,
    pub radius: f32,
    pub(crate) shape: Shape,
}

impl Anomaly {
    /// The usual one of `kind`, reaching as far as its kind does.
    #[cfg(test)]
    pub(crate) fn new(kind: AnomalyKind, index: u16) -> Self {
        Self {
            kind,
            index,
            radius: kind.radius(),
            shape: Shape::ROUND,
        }
    }

    /// The ground it covers, on every bearing.
    pub(crate) fn footprint(&self) -> Footprint {
        Footprint {
            radius: self.radius,
            shape: self.shape,
        }
    }

    /// How big it is against its kind's usual, 1.0 for the story's rows: a
    /// scatter row's ghost or shimmer takes its whirl, tell, sound and drift
    /// from it (`whirl_pace`, `drift_pace`).
    pub(crate) fn variety(&self) -> f32 {
        if self.index < scatter::FIRST {
            1.0
        } else {
            self.radius / self.kind.radius()
        }
    }
}

/// How fast a ghost of `variety` whirls against the usual: the bigger, the
/// slower, a small one's spin a trap.
pub(crate) fn whirl_pace(variety: f32) -> f32 {
    1.0 / variety
}

/// The smallest, the usual and the largest shimmer, and the pace each
/// drifts at (the usual 1.0).
pub(crate) const SHIMMER_SIZES: [f32; 3] = [0.5, 1.0, 2.5];
pub(crate) const SHIMMER_PACES: [f32; 3] = [3.0, 1.0, 0.5];

/// How fast a shimmer of `variety` drifts (and ticks) against the usual: a
/// small one is quick and a big one slow, the pace falling evenly with the
/// size's logarithm between the sizes above.
pub(crate) fn drift_pace(variety: f32) -> f32 {
    let variety = variety.clamp(SHIMMER_SIZES[0], SHIMMER_SIZES[2]);
    let leg = usize::from(variety > SHIMMER_SIZES[1]);
    let (small, large) = (SHIMMER_SIZES[leg], SHIMMER_SIZES[leg + 1]);
    let along = (variety / small).ln() / (large / small).ln();
    SHIMMER_PACES[leg] * (SHIMMER_PACES[leg + 1] / SHIMMER_PACES[leg]).powf(along)
}

/// The grinder at the head of the Golden Sphere's crater ramp spans the 9 m
/// bed, so no walker slips past it; vehicles it ignores.
pub(crate) const RAMP_GRINDER_RADIUS: f32 = 4.8;

/// How an anomaly keeps watch: always, or (a sleeper) only once a living
/// body has crossed it, so the first through walks on and the next dies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Temper {
    Always,
    Sleeper,
}

/// A sleeper's state: dormant, crossed by a body, arming in `WAKE_DELAY`
/// once the body is out, or awake until it goes off once (on a body or a nut).
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub(crate) enum Sleep {
    Dormant,
    /// A living body is in its reach: the fuse waits for it to leave.
    Crossing,
    /// Awake from this elapsed second.
    Waking(f32),
    Awake,
}

/// Seconds a sleeper takes to wake once the body that crossed it is out: the
/// one ten steps behind arrives about then.
pub(crate) const WAKE_DELAY: f32 = 2.0;

/// The sleeper's next state at `now`: a living body `inside` its reach this
/// frame, or `discharged` (it went off, or a nut set it off).
pub(crate) fn wake(sleep: Sleep, inside: bool, discharged: bool, now: f32) -> Sleep {
    match sleep {
        _ if discharged => Sleep::Dormant,
        Sleep::Dormant if inside => Sleep::Crossing,
        Sleep::Crossing if !inside => Sleep::Waking(now + WAKE_DELAY),
        Sleep::Waking(at) if now >= at => Sleep::Awake,
        other => other,
    }
}

/// Links a bolt to its partner's spot: the two strike together and the
/// bolt arcs along the ground between them, so the gap is the trap.
#[derive(Component, Clone, Copy, Debug)]
pub(crate) struct Link(pub Vec2);

/// From the nearest point of the segment `a`-`b` to `point`.
pub(crate) fn segment_offset(point: Vec2, a: Vec2, b: Vec2) -> Vec2 {
    let along = b - a;
    let t = ((point - a).dot(along) / along.length_squared().max(1e-6)).clamp(0.0, 1.0);
    point - (a + along * t)
}

/// A shimmer the stalker sends: once they come within `SEND_REACH` of
/// `trigger`, it drifts once across `through`, onto the line just walked.
#[derive(Component, Clone, Copy, Debug)]
pub(crate) struct Sends {
    pub trigger: Vec2,
    pub through: Vec2,
}

/// How near the trigger the stalker comes to send a shimmer.
const SEND_REACH: f32 = 4.0;

impl Sends {
    pub(crate) fn tripped(&self, stalker: Vec2) -> bool {
        stalker.distance(self.trigger) < SEND_REACH
    }
}

/// A sent shimmer, and how it drifted before: crossing, until a respawn or
/// a load sets it back.
#[derive(Component)]
pub(crate) struct Sent(Drift);

/// The stalker's own act found it, and the map pencils it: they died in it,
/// they passed through it, or a nut, a stone or another thing they threw or
/// laid came down in it. A Mutt's, a machine's, a car's or a crew member's
/// death or passage does not.
#[derive(Component)]
pub(crate) struct Found;

/// Its clock: when a grinder or ghost is spent until, and the next bolt.
#[derive(Component, Default)]
pub(crate) struct Cycle {
    pub calm_until: f32,
    pub next_strike: f32,
}

/// How long a body has stood on heat patches lately, in seconds; it cools
/// off as fast once clear.
#[derive(Component, Default)]
pub(crate) struct Scorched(pub f32);

/// How long a body has stood in a witch's jelly, in seconds; like heat, it
/// wears off as fast once clear.
#[derive(Component, Default)]
pub(crate) struct Immersed(pub f32);

/// A merry ghost threw this body along the ground by so far, this frame.
#[derive(Component, Clone, Copy, Debug)]
pub(crate) struct Shoved(pub Vec2);

/// A body the anomalies leave be: Arthur while a scene has him.
#[derive(Component)]
pub(crate) struct Spared;

/// Anomalies the stalker has found, by index: kept by the save.
#[derive(Resource, Default, Clone, Debug, PartialEq)]
pub struct Discoveries(pub BTreeSet<u16>);

/// The stalker brushed a silver cobweb: their heart stops when `timer` runs
/// out. The game never says why; `cobweb` (its placement row) is kept only so
/// the death can be put down to it internally.
#[derive(Component)]
pub(crate) struct HeartFailure {
    pub timer: Timer,
    pub cobweb: u16,
}

impl HeartFailure {
    /// The full term, from a touch of the cobweb in row `cobweb`.
    pub(crate) fn new(cobweb: u16) -> Self {
        Self {
            timer: Timer::from_seconds(HEART_FAILURE_SECONDS, TimerMode::Once),
            cobweb,
        }
    }
}

/// An anomaly went off on something: took a body (or the galosh), slammed a
/// nut flat (a bald), or struck (a bolt, linked or not, whether or not
/// anything stood under it). Not a cobweb's touch, which gives nothing away.
#[derive(Message, Clone, Copy, Debug, PartialEq)]
pub struct AnomalyDischarged {
    /// Its row in `placements` (`Anomaly::index`).
    pub index: u16,
    pub kind: AnomalyKind,
    /// Where it went off: the body or nut it took, or the bolt's pole.
    pub at: Vec3,
}

/// Kirill's three minutes in the novel are an evening; the game keeps them short.
pub(crate) const HEART_FAILURE_SECONDS: f32 = 180.0;
/// A grinder lies spent this long after feeding.
pub(crate) const GRINDER_REST: f32 = 600.0;
/// A merry ghost whirls this long of every `GHOST_PERIOD` seconds.
const GHOST_ACTIVE: f32 = 14.0;
const GHOST_PERIOD: f32 = 45.0;
/// Seconds between bolts, and the sparks' warning before one.
pub(crate) const STRIKE_PERIOD: f32 = 9.0;
pub(crate) const STRIKE_WARNING: f32 = 1.5;
/// How long a bolt lasts.
pub(crate) const STRIKE_FLASH: f32 = 0.2;
/// Seconds on a heat patch that kill.
const SCORCH_LIMIT: f32 = 2.5;
/// Seconds standing in a witch's jelly that kill.
const JELLY_IMMERSION: f32 = 3.0;
/// How far a ghost throws a body lying low, at least and at most, and how
/// far clear of its whirl it lands when it can.
const SHOVE_MIN: f32 = 2.0;
const SHOVE_MAX: f32 = 4.0;
const SHOVE_CLEAR: f32 = 0.5;

/// Where a merry ghost reaching `radius` on the body's bearing throws a
/// body lying `offset` from its centre: straight out, 2-4 m, clear of the
/// whirl when that is in reach.
pub(crate) fn shove(offset: Vec2, radius: f32) -> Vec2 {
    let out = offset.normalize_or(Vec2::X);
    let reach = (radius - offset.length() + SHOVE_CLEAR).clamp(SHOVE_MIN, SHOVE_MAX);
    out * reach
}

/// Lands each body a ghost threw, on the ground where it fell.
pub(super) fn throw_shoved(
    mut commands: Commands,
    terrain: Res<Terrain>,
    mut bodies: Query<(Entity, &mut Transform, &Shoved, Option<&mut Locomotion>)>,
) {
    for (body, mut pose, &Shoved(by), motion) in &mut bodies {
        if let Some(mut motion) = motion {
            motion.interrupt_actions();
        }
        let at = pose.translation.xz() + by;
        pose.translation = at.extend(terrain.mesh_height_at(at)).xzy();
        commands.entity(body).remove::<Shoved>();
    }
}

/// Where an anomaly lies and what it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Placement {
    pub kind: AnomalyKind,
    pub at: Vec3,
    /// Its mean reach and outline (`Footprint`): the authored ones until
    /// `placements` lays the baked table over them.
    pub radius: f32,
    pub shape: Shape,
    pub temper: Temper,
    /// The placement index of a lightning's partner.
    pub link: Option<u16>,
    /// A shimmer's trigger and the line it is sent across.
    pub sends: Option<(Vec2, Vec2)>,
}

impl Placement {
    /// The ground it covers, on every bearing.
    #[cfg(test)]
    pub(crate) fn footprint(&self) -> Footprint {
        Footprint {
            radius: self.radius,
            shape: self.shape,
        }
    }

    /// The usual one: its kind's radius, always on watch, alone.
    pub(crate) fn new(kind: AnomalyKind, at: Vec3) -> Self {
        Self {
            kind,
            at,
            radius: kind.radius(),
            shape: Shape::ROUND,
            temper: Temper::Always,
            link: None,
            sends: None,
        }
    }
}

/// The Garage's silver cobweb's row in `placements`: the one strung over the
/// canisters, which Kirill backs into on Chapter 1's run.
pub(crate) const GARAGE_COBWEB: u16 = OPEN_GROUND.len() as u16 + 1;

/// Kirill's brush with the Garage's cobweb belongs to the story, which
/// keeps what comes of it to itself; it starts no heart failure here.
fn authored_touch(who: Who, index: u16) -> bool {
    who == Who::Kirill && index == GARAGE_COBWEB
}

/// The fixed spots, in world xz, of the anomalies not tied to the Garage.
const OPEN_GROUND: [(AnomalyKind, Vec2); 9] = [
    (AnomalyKind::MosquitoBald, Vec2::new(-13.0, 10.0)),
    (AnomalyKind::MosquitoBald, map(640.0, 352.0)),
    (AnomalyKind::MeatGrinder, Vec2::new(70.0, 40.0)),
    (AnomalyKind::MerryGhost, Vec2::new(21.0, -12.0)),
    (AnomalyKind::BurningFluff, map(645.0, 300.0)),
    (AnomalyKind::Lightning, map(860.0, 425.0)),
    (AnomalyKind::HeatPatch, map(600.0, 420.0)),
    (AnomalyKind::WitchsJelly, map(700.0, 300.0)),
    // 38 m off the marked road by its sixteenth and seventeenth markers.
    (AnomalyKind::CrawlingShimmer, Vec2::new(179.0, 104.0)),
];

/// Every anomaly, in save order: the open ground's, then the Garage's, then
/// the bald barring the straight way from the last marker to the Garage,
/// Chapter 4's and the crater seal's, then the scatter's (41 on); each with
/// its own baked footprint (`footprint.rs`).
pub(crate) fn placements(terrain: &Terrain) -> Vec<Placement> {
    let mut all = authored_placements(terrain);
    footprint::lay(&mut all);
    all
}

/// The same rows at their authored reach: a kind's base radius, or the one
/// a story row was given. What the footprints are baked from.
pub(crate) fn authored_placements(terrain: &Terrain) -> Vec<Placement> {
    let on_ground = |at: Vec2| at.extend(terrain.mesh_height_at(at)).xzy();
    // Chapter 4's rows come last: the indices are the save's keys.
    let mut old = OPEN_GROUND
        .iter()
        .map(|&(kind, at)| (kind, on_ground(at)))
        .chain([
            (AnomalyKind::WitchsJelly, garage::jelly_pit()),
            (AnomalyKind::SilverCobweb, garage::canisters()),
            (AnomalyKind::Shadow, garage::gate_tyre()),
            (AnomalyKind::MosquitoBald, on_ground(barring_bald())),
        ])
        .map(|(kind, at)| Placement::new(kind, at))
        .collect::<Vec<_>>();
    let first = old.len();
    old.extend(chapter_four::rows(terrain, chapter_four::ROWS, first));
    let first = old.len();
    old.extend(chapter_four::rows(terrain, crater_seal::SEAL, first));
    // The scatter's batch, baked offline (`scatter.rs`), after them all.
    debug_assert_eq!(old.len(), usize::from(scatter::FIRST));
    old.extend(scatter::rows(terrain));
    old
}

/// The bald barring the straight way from the last marker to the Garage.
pub(crate) fn barring_bald() -> Vec2 {
    let (last_marker, _) = markers::marker(markers::MARKERS);
    last_marker.lerp(garage::landing(), 0.45)
}

/// The anomaly's tell, drawn under its entity (`tells.rs`).
pub(super) fn spawn_anomalies(
    mut commands: Commands,
    terrain: Res<Terrain>,
    roots: Query<Entity, With<ZoneRoot>>,
) {
    let Ok(root) = roots.single() else {
        return;
    };
    let all = placements(&terrain);
    for (index, placement) in all.iter().enumerate() {
        let kind = placement.kind;
        let partner = placement.link.and_then(|link| all.get(usize::from(link)));
        // A linked pair strikes together: both keep the lower index's clock.
        let clock = placement
            .link
            .map_or(index, |link| index.min(usize::from(link)));
        let mut anomaly = commands.spawn((
            Anomaly {
                kind,
                index: index as u16,
                radius: placement.radius,
                shape: placement.shape,
            },
            Cycle {
                next_strike: STRIKE_PERIOD * (1.0 + clock as f32 * 0.37),
                ..default()
            },
            Transform::from_translation(placement.at),
            Visibility::default(),
            ChildOf(root),
        ));
        if placement.temper == Temper::Sleeper {
            anomaly.insert(Sleep::Dormant);
        }
        if let Some(partner) = partner {
            anomaly.insert(Link(partner.at.xz()));
        }
        if let Some((trigger, through)) = placement.sends {
            anomaly.insert(Sends { trigger, through });
        }
    }
}

/// Marks the anomalies a restored save had found, and unmarks those it had
/// not (found since, in the game a load replaces).
pub(super) fn restore_discoveries(
    mut commands: Commands,
    discoveries: Res<Discoveries>,
    anomalies: Query<(Entity, &Anomaly, Option<Ref<Found>>)>,
) {
    if !discoveries.is_changed() {
        return;
    }
    for (entity, anomaly, found) in &anomalies {
        let saved = discoveries.0.contains(&anomaly.index);
        // Found this frame and not yet recorded (`record_found`): keep it.
        let settled = found.as_ref().is_some_and(|found| !found.is_added());
        if saved && found.is_none() {
            commands.entity(entity).insert(Found);
        } else if settled && !saved {
            commands.entity(entity).remove::<Found>();
        }
    }
}

/// A newly found anomaly: the save learns of it. No hover text (what the
/// stalker knows is on his map), and click orders do not steer round it:
/// he keeps clear by memory and his pencilled map.
pub(crate) fn record_found(
    mut discoveries: ResMut<Discoveries>,
    found: Query<&Anomaly, Added<Found>>,
) {
    for anomaly in &found {
        discoveries.0.insert(anomaly.index);
    }
}

/// The two systems that put the stalker's find on the list the save keeps,
/// in the order that matters: the death is read before the list is, in the
/// frame the stalker died.
pub(super) fn record_finds() -> ScheduleConfigs<ScheduleSystem> {
    use crate::player::{drive_carrier, drive_vehicle, fly_galosh, move_player};

    (
        find_killer,
        find_passage
            .after(move_player)
            .after(drive_vehicle)
            .after(fly_galosh)
            .after(drive_carrier),
        record_found,
    )
        .chain()
}

/// The stalker's own death in an anomaly puts it on the map. Another's death
/// (crew, Arthur), a Mutt's or a wreck's does not, and neither does a
/// cobweb's heart failure: the stalker dies elsewhere, not in it, and the
/// game never tells the cobweb's part.
pub(super) fn find_killer(
    mut commands: Commands,
    mut deaths: MessageReader<Died>,
    anomalies: Query<(Entity, &Anomaly)>,
) {
    for died in deaths.read().filter(|died| died.who == Who::Stalker) {
        let Cause::Anomaly { index, .. } = died.cause else {
            continue;
        };
        for (entity, _) in anomalies
            .iter()
            .filter(|(_, anomaly)| anomaly.index == index)
        {
            commands.entity(entity).insert((Found, Reveal::new()));
        }
    }
}

/// The farthest the stalker moves in one frame and still has travelled
/// (m): the fastest vehicle (24 m/s) over the longest frame the clock allows
/// (a quarter second) is 6 m, so a longer step is a jump, a load or a lift.
const PASSAGE_JUMP: f32 = 12.0;

/// Where the stalker's passage stood in the last frame, and what carried
/// it (the vehicle at the wheel, none on foot): the segment to the next
/// frame's is what they travelled. `frame` is the frame it was read in: a
/// pause (the system does not run) or a load made meanwhile breaks the chain.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Passage {
    by: Option<Entity>,
    pub(super) at: Vec3,
    frame: u32,
    moving: bool,
}

impl Passage {
    /// Where this frame's movement started, including a hull's final braking step.
    pub(super) fn travel_from(self, previous: Option<Self>) -> Option<Vec3> {
        let before = previous?;
        (before.by == self.by
            && before.frame.wrapping_add(1) == self.frame
            && before.at != self.at
            && before.at.distance(self.at) <= PASSAGE_JUMP
            && (before.moving || self.moving))
            .then_some(before.at)
    }
}

/// The stalker, unless a rescue has them slung.
pub(super) type Wanderers<'w, 's> =
    Query<'w, 's, (&'static Transform, Option<&'static Driving>), (With<Player>, Without<Slung>)>;

/// The vehicles whose passage is the stalker's: not a wreck that holds its
/// crew, and not one hanging from the rescue helicopter.
pub(super) type Mounts<'w, 's> = Query<
    'w,
    's,
    (
        &'static Transform,
        AnyOf<(&'static Vehicle, &'static Galosh, &'static Carrier)>,
    ),
    (Without<Stranded>, Without<Slung>),
>;

/// Whether passing through an anomaly of `kind` gives it away. The cobweb
/// does not: the stalker's heart fails only after they left it, and the game
/// never tells the cobweb's part (see `find_killer`).
fn passage_finds(kind: AnomalyKind) -> bool {
    kind != AnomalyKind::SilverCobweb
}

/// The stalker's passage this frame: their own place on foot, or the hull
/// of the vehicle they drive. The hull's height matters even for the galosh.
/// Parked poses are retained for the first frame of motion, and a wreck ends
/// the passage.
pub(super) fn passage_of(stalkers: &Wanderers, mounts: &Mounts, frame: u32) -> Option<Passage> {
    let (pose, driving) = stalkers.single().ok()?;
    let Some(Driving(vehicle)) = driving else {
        return Some(Passage {
            by: None,
            at: pose.translation,
            frame,
            moving: true,
        });
    };
    let (hull, parts) = mounts.get(*vehicle).ok()?;
    let (_, moving) = hull_of(parts)?;
    Some(Passage {
        by: Some(*vehicle),
        at: hull.translation,
        frame,
        moving,
    })
}

/// The stalker's passage through an anomaly puts it on the map, though they
/// lived: every anomaly their path since the last frame entered, on foot or
/// aboard a vehicle moving under them. A creature's, a crew member's or
/// Arthur's passage does not, nor the cobweb's (`passage_finds`); nor does it
/// count as the anomaly going off (`Anomalies triggered`).
pub(super) fn find_passage(
    mut commands: Commands,
    homeward: Homeward,
    (stalkers, mounts): (Wanderers, Mounts),
    field: AnomalyField,
    found: Query<(), With<Found>>,
    frames: Res<FrameCount>,
    mut last: Local<Option<Passage>>,
) {
    // The bodies are being brought home: this step is a jump, not travel.
    let now = if bringing_home(homeward) {
        None
    } else {
        passage_of(&stalkers, &mounts, frames.0)
    };
    let before = last.take();
    let Some(now) = now else {
        return;
    };
    *last = Some(now);
    let from = now.travel_from(before);
    if !now.moving && from.is_none() {
        return;
    }
    for hit in field.swept(from.unwrap_or(now.at), now.at) {
        if passage_finds(hit.kind) && !found.contains(hit.entity) {
            commands.entity(hit.entity).insert(Found);
        }
    }
}

/// Spends grinders and ghosts, and times the bolts; a bolt discharges as it
/// strikes.
pub(super) fn cycle_anomalies(
    time: Res<Time>,
    mut discharges: MessageWriter<AnomalyDischarged>,
    mut anomalies: Query<(&Anomaly, &GlobalTransform, &mut Cycle)>,
) {
    let now = time.elapsed_secs();
    let before = now - time.delta_secs();
    for (anomaly, pole, mut cycle) in &mut anomalies {
        // Struck this frame. One timed for before the Zone was laid (the
        // clock runs through loading) never struck, and is only rescheduled.
        if anomaly.kind == AnomalyKind::Lightning && (before..now).contains(&cycle.next_strike) {
            discharges.write(AnomalyDischarged {
                index: anomaly.index,
                kind: anomaly.kind,
                at: pole.translation(),
            });
        }
        match anomaly.kind {
            AnomalyKind::MerryGhost if now >= cycle.calm_until => {
                // Whirls for `GHOST_ACTIVE`, then calm for the rest of the period.
                if now - cycle.calm_until >= GHOST_ACTIVE {
                    cycle.calm_until = now + GHOST_PERIOD - GHOST_ACTIVE;
                }
            }
            AnomalyKind::Lightning if now >= cycle.next_strike + STRIKE_FLASH => {
                cycle.next_strike = now + STRIKE_PERIOD;
            }
            _ => {}
        }
    }
}

/// What the anomaly is doing at `now`.
pub(crate) fn phase(cycle: &Cycle, now: f32) -> Phase {
    Phase {
        calm: now < cycle.calm_until,
        striking: (cycle.next_strike..cycle.next_strike + STRIKE_FLASH).contains(&now),
        dormant: false,
    }
}

/// The stalker, or what they fly.
type Stalkers<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Transform,
        &'static Locomotion,
        Option<&'static Driving>,
        Has<HeartFailure>,
    ),
    With<Player>,
>;

/// The other mortal bodies: the Chapter 1 crew and Arthur, unless spared.
type Companions<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Mortal,
        &'static Stride,
        &'static Transform,
        Has<HeartFailure>,
        Has<ChapterGaloshRider>,
    ),
    (Without<Player>, Without<Spared>),
>;

/// A body the anomalies judge this frame: who it is, the entity that takes a
/// cobweb's touch or a heat patch's scorch, how it stands, and the vehicle
/// it rides in, if any.
struct Body {
    who: Who,
    entity: Entity,
    at: Vec3,
    moving: bool,
    low: bool,
    living: bool,
    touched: bool,
    ride: Option<HullKind>,
}

impl Body {
    /// What `kind` does to this body: on foot by `effect`, aboard behind
    /// the protection its hull gives (`occupant_effect`).
    fn judge(
        &self,
        kind: AnomalyKind,
        footprint: Footprint,
        phase: Phase,
        victim: Victim,
    ) -> Effect {
        // The scripted Chapter 1 seats share the galosh's heat protection.
        // Their other encounters retain the companion rules.
        match self
            .ride
            .filter(|_| self.who == Who::Stalker || kind == AnomalyKind::HeatPatch)
        {
            Some(hull) => occupant_effect(kind, footprint, phase, victim, hull),
            None => effect(kind, footprint, phase, victim),
        }
    }
}

/// The vehicles the stalker can ride, as the anomalies see them, and
/// whether a wreck holds its crew aboard (`Stranded`).
type Rides<'w, 's> = Query<
    'w,
    's,
    (
        &'static GlobalTransform,
        AnyOf<(&'static Vehicle, &'static Galosh, &'static Carrier)>,
        Has<Stranded>,
    ),
>;

/// Every body the anomalies act on: the stalker, on foot or at their seat in
/// whatever they ride (judged there behind its hull's protection, moving as
/// it moves; aboard a wreck that stranded them, as someone standing where
/// it stands), and the companions at their feet or on their galosh seats.
fn bodies(stalkers: &Stalkers, companions: &Companions, rides: &Rides) -> Vec<Body> {
    let stalker =
        stalkers
            .single()
            .ok()
            .and_then(|(entity, pose, locomotion, driving, touched)| {
                let (at, moving, ride) = match driving.map(|driving| rides.get(driving.0)) {
                    None => (pose.translation, locomotion.gait.is_moving(), None),
                    Some(Ok((pose, _, true))) => (pose.translation(), false, None),
                    Some(Ok((pose, parts, false))) => {
                        let (hull, moving) = hull_of(parts)?;
                        let seat = pose.translation() + Vec3::Y * hull.seat_height();
                        (seat, moving, Some(hull))
                    }
                    Some(Err(_)) => return None,
                };
                Some(Body {
                    who: Who::Stalker,
                    entity,
                    at,
                    moving,
                    low: locomotion.gait.is_prone(),
                    living: true,
                    touched,
                    ride,
                })
            });
    let others = companions
        .iter()
        .map(|(entity, mortal, stride, pose, touched, seated)| Body {
            who: mortal.0,
            entity,
            at: pose.translation,
            moving: stride.0.is_moving(),
            low: stride.0.is_prone(),
            living: true,
            touched,
            ride: seated.then_some(HullKind::Galosh),
        });
    stalker.into_iter().chain(others).collect()
}

/// The bodies' hazard judge, after every system that changes who rides what
/// in the frame it judges: the stalker boards or leaves (`interact_vehicle`)
/// and the story notes the crew's seats, then walks them. Bevy 0.20's
/// `AutoInsertApplyDeferredPass` puts a sync point on an ordering edge whose
/// earlier system has a deferred buffer: `interact_vehicle` and
/// `note_crew_seats` both carry `Commands`, so their inserts are applied
/// before the judge. So the judge reads the occupancy of this frame, not the
/// last one's: the boarding and leaving frame and the frame a companion sits
/// or steps off are judged as they are. `walk_crew` moves transforms
/// directly (no deferred buffer), so its edge needs no sync point; one sync
/// point can be shared by several edges.
pub(super) fn judge_bodies() -> ScheduleConfigs<ScheduleSystem> {
    trigger_anomalies
        .after(crate::player::interact_vehicle)
        .after(crate::story::crew::note_crew_seats)
        .after(crate::story::crew::walk_crew)
}

/// Kills, scorches or marks whoever an anomaly takes. The first death in a
/// frame is the only one: the Zone stops for it.
pub(super) fn trigger_anomalies(
    mut commands: Commands,
    (time, homeward): (Res<Time>, Homeward),
    (mut run, mut deaths, mut discharges): (
        ResMut<super::ZoneRun>,
        MessageWriter<Died>,
        MessageWriter<AnomalyDischarged>,
    ),
    (stalkers, companions): (Stalkers, Companions),
    (mut scorched, mut immersed): (Query<&mut Scorched>, Query<&mut Immersed>),
    rides: Rides,
    mut anomalies: Query<Watch>,
) {
    if bringing_home(homeward) {
        return;
    }
    let now = time.elapsed_secs();
    let dt = time.delta_secs();
    for body in bodies(&stalkers, &companions, &rides) {
        let (mut scorching, mut soaking) = (false, false);
        for (_, anomaly, center, mut cycle, link, mut sleep) in &mut anomalies {
            let (offset, height) =
                footprint_offset(center.translation(), link.map(|link| link.0), body.at);
            let victim = Victim {
                offset,
                height,
                moving: body.moving,
                low: body.low,
                living: body.living,
            };
            let phase = Phase {
                dormant: sleep.as_deref().is_some_and(|sleep| *sleep != Sleep::Awake),
                ..phase(&cycle, now)
            };
            match body.judge(anomaly.kind, anomaly.footprint(), phase, victim) {
                Effect::None => continue,
                // A heart already failing fails no faster.
                Effect::Touch if body.touched || authored_touch(body.who, anomaly.index) => {
                    continue;
                }
                Effect::Touch => {
                    commands
                        .entity(body.entity)
                        .insert(HeartFailure::new(anomaly.index));
                    continue;
                }
                Effect::Scorch => {
                    scorching = true;
                    let exposure = scorched.get(body.entity).map_or(0.0, |s| s.0) + dt;
                    if exposure < SCORCH_LIMIT {
                        commands.entity(body.entity).insert(Scorched(exposure));
                        continue;
                    }
                    commands.entity(body.entity).insert(Scorched(0.0));
                }
                Effect::Maim => {
                    soaking = true;
                    let soaked = immersed.get(body.entity).map_or(0.0, |s| s.0) + dt;
                    if soaked < JELLY_IMMERSION {
                        commands
                            .entity(body.entity)
                            .insert((Maimed, Immersed(soaked)));
                        continue;
                    }
                    commands.entity(body.entity).insert(Immersed(0.0));
                }
                Effect::Shove => {
                    commands.entity(body.entity).insert(Shoved(shove(
                        offset,
                        anomaly.footprint().reach_toward(offset),
                    )));
                    continue;
                }
                Effect::Kill => {}
            }
            if anomaly.kind == AnomalyKind::MeatGrinder {
                cycle.calm_until = now + GRINDER_REST;
            }
            if let Some(sleep) = sleep.as_deref_mut() {
                *sleep = wake(*sleep, false, true, now);
            }
            run.anomalies_triggered += 1;
            let (index, kind) = (anomaly.index, anomaly.kind);
            deaths.write(Died {
                who: body.who,
                cause: Cause::Anomaly { kind, index },
                at: body.at,
            });
            discharges.write(AnomalyDischarged {
                index,
                kind,
                at: body.at,
            });
            return;
        }
        if !scorching && let Ok(mut exposure) = scorched.get_mut(body.entity) {
            exposure.0 = (exposure.0 - dt).max(0.0);
        }
        if !soaking && let Ok(mut soaked) = immersed.get_mut(body.entity) {
            soaked.0 = (soaked.0 - dt).max(0.0);
        }
    }
}

/// A load or a respawn on its way: the bodies are about to be moved home.
type Homeward<'w, 's> = (
    MessageReader<'w, 's, LoadSave>,
    MessageReader<'w, 's, Respawn>,
);

/// Whether the bodies are being brought home this frame. The first frame
/// after the death splash still has the dead where they fell (a load puts
/// them back only in PostUpdate), so judging them then would kill them twice.
fn bringing_home((mut loads, mut respawns): Homeward) -> bool {
    loads.read().count() + respawns.read().count() > 0
}

/// What the anomalies' watch reads of each: its linked partner and its sleep.
type Watch = (
    Entity,
    &'static Anomaly,
    &'static GlobalTransform,
    &'static mut Cycle,
    Option<&'static Link>,
    Option<&'static mut Sleep>,
);

/// Wakes the sleepers a living body crosses, and arms the woken ones; a
/// respawn or a load puts them all back to sleep, for the same layout on
/// every attempt.
pub(super) fn wake_sleepers(
    time: Res<Time>,
    mut respawns: MessageReader<Respawn>,
    (stalkers, companions): (Stalkers, Companions),
    rides: Rides,
    mut sleepers: Query<(&Anomaly, &GlobalTransform, Option<&Link>, &mut Sleep)>,
) {
    if respawns.read().count() > 0 {
        for (.., mut sleep) in &mut sleepers {
            *sleep = Sleep::Dormant;
        }
        return;
    }
    let now = time.elapsed_secs();
    let bodies = bodies(&stalkers, &companions, &rides);
    for (anomaly, center, link, mut sleep) in &mut sleepers {
        let center = center.translation();
        let inside = bodies.iter().any(|body| {
            let (offset, height) = footprint_offset(center, link.map(|link| link.0), body.at);
            body.living
                && footprint_edge(anomaly.footprint(), anomaly.kind.reach(), offset, height) < 0.0
        });
        let next = wake(*sleep, inside, false, now);
        if next != *sleep {
            *sleep = next;
        }
    }
}

/// Sends a shimmer across the line the stalker just walked once they trip
/// its trigger; a respawn or a load sets it swinging again.
pub(super) fn send_shimmers(
    mut commands: Commands,
    time: Res<Time>,
    mut respawns: MessageReader<Respawn>,
    stalkers: Query<&Transform, With<Player>>,
    mut shimmers: Query<(Entity, &Sends, &mut Drift, Option<&Sent>)>,
) {
    let now = time.elapsed_secs();
    if respawns.read().count() > 0 {
        for (entity, _, mut drift, sent) in &mut shimmers {
            if let Some(Sent(before)) = sent {
                *drift = *before;
                commands.entity(entity).remove::<Sent>();
            }
        }
        return;
    }
    let Ok(stalker) = stalkers.single() else {
        return;
    };
    for (entity, sends, mut drift, sent) in &mut shimmers {
        if sent.is_none() && sends.tripped(stalker.translation.xz()) {
            commands.entity(entity).insert(Sent(*drift));
            *drift = Drift::crossing(drift.at(now), sends.through, now);
        }
    }
}

/// A stalker who wakes in the hangar after dying wakes whole.
pub(super) fn heal_on_respawn(
    mut commands: Commands,
    mut respawns: MessageReader<Respawn>,
    stalkers: Query<Entity, With<HeartFailure>>,
) {
    if respawns.read().count() == 0 {
        return;
    }
    for stalker in &stalkers {
        commands.entity(stalker).remove::<HeartFailure>();
    }
}

/// The heart of whoever brushed the cobweb stops when its time is up.
pub(super) fn stop_hearts(
    mut commands: Commands,
    time: Res<Time>,
    mut deaths: MessageWriter<Died>,
    mut hearts: Query<(Entity, &Mortal, &Transform, &mut HeartFailure)>,
) {
    for (body, mortal, pose, mut heart) in &mut hearts {
        if heart.timer.tick(time.delta()).just_finished() {
            commands.entity(body).remove::<HeartFailure>();
            deaths.write(Died {
                who: mortal.0,
                cause: Cause::HeartFailure {
                    index: heart.cobweb,
                },
                at: pose.translation,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::{DeathClock, DeathOutcome, Dying, Gait};

    #[test]
    fn a_stalker_who_died_otherwise_wakes_with_a_sound_heart() {
        let mut world = World::new();
        world.init_resource::<Messages<Respawn>>();
        let stalker = world.spawn(HeartFailure::new(1)).id();
        world.write_message(Respawn);
        world
            .run_system_cached(heal_on_respawn)
            .expect("the system runs");
        world.flush();
        assert!(!world.entity(stalker).contains::<HeartFailure>());
    }

    /// A world with one anomaly of `kind` at the origin, ready to judge.
    fn zone_with(kind: AnomalyKind) -> World {
        let mut world = World::new();
        world.insert_resource(Time::<()>::default());
        world.init_resource::<super::super::ZoneRun>();
        world.init_resource::<Messages<Died>>();
        world.init_resource::<Messages<AnomalyDischarged>>();
        world.init_resource::<Messages<Respawn>>();
        world.init_resource::<Messages<crate::save::LoadSave>>();
        world.spawn((
            Anomaly::new(kind, 0),
            Cycle::default(),
            GlobalTransform::default(),
        ));
        world
    }

    fn arthur_at(world: &mut World, x: f32, gait: Gait) -> Entity {
        world
            .spawn((
                Mortal(Who::Arthur),
                Stride(gait),
                Transform::from_xyz(x, 0.0, 0.0),
            ))
            .id()
    }

    /// Judges for `seconds` in tenths, and returns who died.
    fn judge_for(world: &mut World, seconds: f32) -> Vec<Who> {
        for _ in 0..(seconds * 10.0).round() as usize {
            world
                .resource_mut::<Time>()
                .advance_by(std::time::Duration::from_millis(100));
            world
                .run_system_cached(trigger_anomalies)
                .expect("the system runs");
            world.flush();
        }
        world
            .resource_mut::<Messages<Died>>()
            .drain()
            .map(|died| died.who)
            .collect()
    }

    fn discharges(world: &mut World) -> Vec<AnomalyDischarged> {
        let mut all: Vec<_> = world
            .resource_mut::<Messages<AnomalyDischarged>>()
            .drain()
            .collect();
        all.sort_by_key(|discharge| discharge.index);
        all
    }

    /// Renumbers the lone anomaly `zone_with` laid.
    fn renumber(world: &mut World, index: u16) {
        for mut anomaly in world.query::<&mut Anomaly>().iter_mut(world) {
            anomaly.index = index;
        }
    }

    #[test]
    fn a_kill_names_its_anomaly_and_where_it_took_the_body() {
        let mut world = zone_with(AnomalyKind::MosquitoBald);
        renumber(&mut world, 5);
        arthur_at(&mut world, 1.0, Gait::Walk);
        world
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_millis(100));
        world
            .run_system_cached(trigger_anomalies)
            .expect("the system runs");
        let died: Vec<Died> = world.resource_mut::<Messages<Died>>().drain().collect();
        let at = Vec3::new(1.0, 0.0, 0.0);
        let bald = AnomalyKind::MosquitoBald;
        assert_eq!(
            died,
            vec![Died {
                who: Who::Arthur,
                cause: Cause::Anomaly {
                    kind: bald,
                    index: 5
                },
                at,
            }]
        );
        let discharged = AnomalyDischarged {
            index: 5,
            kind: bald,
            at,
        };
        assert_eq!(discharges(&mut world), vec![discharged]);
    }

    #[test]
    // The cobweb gives nothing away at the touch: no death, no discharge, no
    // find. Only the failing heart keeps, for the game's own books, which
    // cobweb it was.
    fn a_cobweb_marks_the_heart_with_its_index_and_nothing_else() {
        let mut world = zone_with(AnomalyKind::SilverCobweb);
        renumber(&mut world, 4);
        let arthur = arthur_at(&mut world, 0.5, Gait::Walk);
        assert!(judge_for(&mut world, 0.1).is_empty());
        assert!(discharges(&mut world).is_empty());
        let heart = world.get::<HeartFailure>(arthur).expect("touched");
        assert_eq!(heart.cobweb, 4);
        let found = world
            .query_filtered::<(), (With<Anomaly>, With<Found>)>()
            .iter(&world)
            .count();
        assert_eq!(found, 0, "the cobweb stays unfound");
    }

    #[test]
    fn a_stopped_heart_is_put_down_to_its_cobweb_where_the_body_is() {
        let mut world = World::new();
        world.insert_resource(Time::<()>::default());
        world.init_resource::<Messages<Died>>();
        let at = Vec3::new(2.0, 0.5, 3.0);
        let arthur = world
            .spawn((
                Mortal(Who::Arthur),
                Transform::from_translation(at),
                HeartFailure {
                    timer: Timer::from_seconds(1.0, TimerMode::Once),
                    cobweb: 4,
                },
            ))
            .id();
        world
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_millis(1100));
        world
            .run_system_cached(stop_hearts)
            .expect("the system runs");
        world.flush();
        let died: Vec<Died> = world.resource_mut::<Messages<Died>>().drain().collect();
        let cause = Cause::HeartFailure { index: 4 };
        assert_eq!(
            died,
            vec![Died {
                who: Who::Arthur,
                cause,
                at
            }]
        );
        assert!(!world.entity(arthur).contains::<HeartFailure>());
    }

    #[test]
    // A linked pair strikes together, and a bald takes a body in the same
    // frame: each discharge keeps its own anomaly, kind and spot.
    fn simultaneous_discharges_keep_their_sources() {
        let mut world = zone_with(AnomalyKind::MosquitoBald);
        arthur_at(&mut world, 1.0, Gait::Walk);
        let poles = [
            (20, Vec3::new(100.0, 0.0, 0.0)),
            (21, Vec3::new(110.0, 0.0, 0.0)),
        ];
        for (index, at) in poles {
            let partner = if index == 20 { poles[1].1 } else { poles[0].1 };
            world.spawn((
                Anomaly::new(AnomalyKind::Lightning, index),
                Cycle {
                    next_strike: 1.0,
                    ..default()
                },
                GlobalTransform::from_translation(at),
                Link(partner.xz()),
            ));
        }
        world
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_millis(1050));
        world
            .run_system_cached(cycle_anomalies)
            .expect("the system runs");
        world
            .run_system_cached(trigger_anomalies)
            .expect("the system runs");
        let bolt = AnomalyKind::Lightning;
        assert_eq!(
            discharges(&mut world),
            vec![
                AnomalyDischarged {
                    index: 0,
                    kind: AnomalyKind::MosquitoBald,
                    at: Vec3::new(1.0, 0.0, 0.0),
                },
                AnomalyDischarged {
                    index: 20,
                    kind: bolt,
                    at: poles[0].1,
                },
                AnomalyDischarged {
                    index: 21,
                    kind: bolt,
                    at: poles[1].1,
                },
            ]
        );
        // The rest of the flash is the same strike.
        world
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_millis(100));
        world
            .run_system_cached(cycle_anomalies)
            .expect("the system runs");
        assert!(discharges(&mut world).is_empty());
    }

    #[test]
    // A bolt timed before the Zone was laid (the clock ran through the
    // loading screen) never struck, so it discharges nothing.
    fn a_strike_missed_while_loading_discharges_nothing() {
        let mut world = World::new();
        world.insert_resource(Time::<()>::default());
        world.init_resource::<Messages<AnomalyDischarged>>();
        world.spawn((
            Anomaly::new(AnomalyKind::Lightning, 2),
            Cycle {
                next_strike: 1.0,
                ..default()
            },
            GlobalTransform::default(),
        ));
        world
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_secs(30));
        world
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_millis(16));
        world
            .run_system_cached(cycle_anomalies)
            .expect("the system runs");
        assert!(discharges(&mut world).is_empty());
    }

    #[test]
    fn a_companion_walking_into_a_bald_dies_by_name() {
        let mut world = zone_with(AnomalyKind::MosquitoBald);
        arthur_at(&mut world, 1.0, Gait::Walk);
        assert_eq!(judge_for(&mut world, 0.1), vec![Who::Arthur]);
        let found = world
            .query_filtered::<(), (With<Anomaly>, With<Found>)>()
            .iter(&world)
            .count();
        assert_eq!(found, 0, "a companion's death puts nothing on the map");
    }

    #[test]
    // The first frame after the death splash still has the dead where they
    // fell: a load or a respawn about to move them is not judged again.
    fn a_body_being_brought_home_is_not_judged() {
        let mut world = zone_with(AnomalyKind::MosquitoBald);
        arthur_at(&mut world, 1.0, Gait::Idle);
        world.write_message(crate::save::LoadSave(crate::save::progress_sample()));
        assert!(judge_for(&mut world, 0.1).is_empty(), "a load is coming");
        world.write_message(Respawn);
        assert!(
            judge_for(&mut world, 0.1).is_empty(),
            "a respawn is moving him"
        );
        assert_eq!(judge_for(&mut world, 0.1), vec![Who::Arthur]);
    }

    #[test]
    // A shimmer takes only what moves: lying still ("Down!", or a stalker
    // gone prone) is not moving; crawling is.
    fn a_shimmer_spares_a_body_lying_still() {
        let mut world = zone_with(AnomalyKind::CrawlingShimmer);
        let arthur = arthur_at(&mut world, 1.0, Gait::Prone);
        let mut lying = Locomotion::default();
        lying.gait = Gait::Prone;
        let red = world
            .spawn((
                Player::default(),
                lying,
                Transform::from_xyz(-1.0, 0.0, 0.0),
            ))
            .id();
        assert!(judge_for(&mut world, 0.5).is_empty(), "both lie still");
        world.entity_mut(arthur).insert(Stride(Gait::Crawl));
        assert_eq!(judge_for(&mut world, 0.1), vec![Who::Arthur]);
        world.entity_mut(arthur).despawn();
        if let Some(mut locomotion) = world.get_mut::<Locomotion>(red) {
            locomotion.gait = Gait::Crawl;
        }
        assert_eq!(judge_for(&mut world, 0.1), vec![Who::Stalker]);
    }

    #[test]
    fn avatar_crouch_shimmer_still_distinguishes_idle_from_moving() {
        let mut world = zone_with(AnomalyKind::CrawlingShimmer);
        let mut crouching = Locomotion::default();
        crouching.gait = Gait::CrouchIdle;
        let red = world
            .spawn((
                Player::default(),
                crouching,
                Transform::from_xyz(-1.0, 0.0, 0.0),
            ))
            .id();
        assert!(judge_for(&mut world, 0.5).is_empty());
        world.get_mut::<Locomotion>(red).expect("player").gait = Gait::CrouchWalk;
        assert_eq!(judge_for(&mut world, 0.1), vec![Who::Stalker]);
    }

    #[test]
    fn two_bodies_in_one_bald_die_once() {
        let mut world = zone_with(AnomalyKind::MosquitoBald);
        arthur_at(&mut world, 1.0, Gait::Walk);
        world.spawn((Player::default(), Transform::from_xyz(-1.0, 0.0, 0.0)));
        assert_eq!(judge_for(&mut world, 0.1).len(), 1);
    }

    #[test]
    fn heat_exposure_counts_per_body() {
        let mut world = zone_with(AnomalyKind::HeatPatch);
        arthur_at(&mut world, 3.0, Gait::Idle);
        world.spawn((Player::default(), Transform::from_xyz(-3.0, 0.0, 0.0)));
        // Together 3 s of scorching, each 1.5 s: short of `SCORCH_LIMIT`.
        assert!(judge_for(&mut world, 1.5).is_empty());
    }

    #[test]
    fn a_spared_body_walks_through() {
        let mut world = zone_with(AnomalyKind::MeatGrinder);
        let arthur = arthur_at(&mut world, 0.5, Gait::Walk);
        world.entity_mut(arthur).insert(Spared);
        assert!(judge_for(&mut world, 0.5).is_empty());
    }

    #[test]
    // A crawl across a bald takes far longer than the fuse: it only starts
    // once the body is out, for the one ten steps behind.
    fn a_sleeper_wakes_only_once_the_body_has_crossed() {
        let mut sleep = Sleep::Dormant;
        for tenth in 0..100 {
            sleep = wake(sleep, true, false, tenth as f32 * 0.1);
        }
        assert_ne!(sleep, Sleep::Awake, "still crossing after 10 s");
        sleep = wake(sleep, false, false, 10.0);
        assert_eq!(sleep, Sleep::Waking(10.0 + WAKE_DELAY));
        assert_eq!(wake(sleep, true, false, 12.1), Sleep::Awake);
    }

    #[test]
    // The layout is the same on every attempt: a retry finds every sleeper
    // asleep again, whatever the fatal try woke.
    fn a_respawn_puts_every_sleeper_back_to_sleep() {
        let mut world = zone_with(AnomalyKind::MosquitoBald);
        let sleepers: Vec<Entity> = [Sleep::Awake, Sleep::Waking(5.0), Sleep::Crossing]
            .into_iter()
            .map(|sleep| {
                world
                    .spawn((
                        Anomaly::new(AnomalyKind::MosquitoBald, 1),
                        GlobalTransform::from_xyz(500.0, 0.0, 0.0),
                        sleep,
                    ))
                    .id()
            })
            .collect();
        world.write_message(Respawn);
        world
            .run_system_cached(wake_sleepers)
            .expect("the system runs");
        for sleeper in sleepers {
            assert_eq!(world.get::<Sleep>(sleeper), Some(&Sleep::Dormant));
        }
    }

    #[test]
    fn a_sleeper_spares_the_first_and_takes_the_second() {
        assert_eq!(wake(Sleep::Dormant, true, false, 9.0), Sleep::Crossing);
        assert_eq!(
            wake(Sleep::Crossing, false, false, 10.0),
            Sleep::Waking(12.0)
        );
        assert_eq!(wake(Sleep::Dormant, false, false, 10.0), Sleep::Dormant);
        assert_eq!(
            wake(Sleep::Waking(12.0), false, false, 11.9),
            Sleep::Waking(12.0)
        );
        assert_eq!(wake(Sleep::Waking(12.0), false, false, 12.1), Sleep::Awake);
        assert_eq!(wake(Sleep::Awake, true, false, 20.0), Sleep::Awake);
        assert_eq!(wake(Sleep::Awake, false, true, 20.0), Sleep::Dormant);
        assert_eq!(wake(Sleep::Waking(30.0), false, true, 20.0), Sleep::Dormant);
    }

    #[test]
    fn a_dormant_bald_kills_no_one() {
        let bald = AnomalyKind::MosquitoBald;
        let dormant = Phase {
            dormant: true,
            ..default()
        };
        assert_eq!(
            effect(bald, bald.radius(), dormant, standing(Vec2::X)),
            Effect::None
        );
    }

    #[test]
    fn a_linked_bolt_kills_between_its_poles() {
        let lightning = AnomalyKind::Lightning;
        let striking = Phase {
            striking: true,
            ..default()
        };
        let (a, b) = (Vec2::ZERO, Vec2::new(10.0, 0.0));
        let between = segment_offset(Vec2::new(5.0, 1.0), a, b);
        let aside = segment_offset(Vec2::new(5.0, 6.0), a, b);
        let past = segment_offset(Vec2::new(16.0, 0.0), a, b);
        let radius = lightning.radius();
        assert_eq!(
            effect(lightning, radius, striking, standing(between)),
            Effect::Kill
        );
        assert_eq!(
            effect(lightning, radius, striking, standing(aside)),
            Effect::None
        );
        assert_eq!(
            effect(lightning, radius, striking, standing(past)),
            Effect::None
        );
    }

    #[test]
    fn the_ramp_grinder_spans_a_9_m_bed() {
        let grinder = AnomalyKind::MeatGrinder;
        let edge = standing(Vec2::X * 4.5);
        assert_eq!(
            effect(grinder, RAMP_GRINDER_RADIUS, Phase::default(), edge),
            Effect::Kill
        );
        assert_eq!(
            effect(grinder, grinder.radius(), Phase::default(), edge),
            Effect::None
        );
    }

    #[test]
    fn a_sent_shimmer_waits_for_the_stalker() {
        let sends = Sends {
            trigger: Vec2::new(10.0, 0.0),
            through: Vec2::ZERO,
        };
        assert!(!sends.tripped(Vec2::new(15.0, 0.0)));
        assert!(sends.tripped(Vec2::new(12.0, 1.0)));
    }

    fn standing(at: Vec2) -> Victim {
        Victim {
            offset: at,
            height: 0.0,
            moving: false,
            low: false,
            living: true,
        }
    }

    #[test]
    fn a_bald_crushes_anything_over_it_up_to_twenty_five_meters() {
        let calm = Phase::default();
        let bald = AnomalyKind::MosquitoBald;
        assert_eq!(
            effect(bald, bald.radius(), calm, standing(Vec2::X)),
            Effect::Kill
        );
        let galosh = Victim {
            height: 5.0,
            living: false,
            moving: true,
            ..standing(Vec2::ZERO)
        };
        assert_eq!(effect(bald, bald.radius(), calm, galosh), Effect::Kill);
        let high = Victim {
            height: 26.0,
            ..galosh
        };
        assert_eq!(effect(bald, bald.radius(), calm, high), Effect::None);
        assert_eq!(
            effect(bald, bald.radius(), calm, standing(Vec2::X * 5.0)),
            Effect::None
        );
    }

    #[test]
    fn a_grinder_takes_only_the_living_and_only_when_not_spent() {
        let grinder = AnomalyKind::MeatGrinder;
        let victim = standing(Vec2::ZERO);
        assert_eq!(
            effect(grinder, grinder.radius(), Phase::default(), victim),
            Effect::Kill
        );
        let spent = Phase {
            calm: true,
            ..default()
        };
        assert_eq!(
            effect(grinder, grinder.radius(), spent, victim),
            Effect::None
        );
        let empty = Victim {
            living: false,
            ..victim
        };
        assert_eq!(
            effect(grinder, grinder.radius(), Phase::default(), empty),
            Effect::None
        );
    }

    #[test]
    fn lying_flat_saves_the_stalker_from_a_bolt() {
        let striking = Phase {
            striking: true,
            ..default()
        };
        let lightning = AnomalyKind::Lightning;
        let standing = standing(Vec2::Y);
        assert_eq!(
            effect(lightning, lightning.radius(), Phase::default(), standing),
            Effect::None
        );
        assert_eq!(
            effect(lightning, lightning.radius(), striking, standing),
            Effect::Kill
        );
        let flat = Victim {
            low: true,
            ..standing
        };
        assert_eq!(
            effect(lightning, lightning.radius(), striking, flat),
            Effect::None
        );
    }

    #[test]
    fn the_shimmer_takes_only_what_moves() {
        let shimmer = AnomalyKind::CrawlingShimmer;
        let still = standing(Vec2::X * 2.0);
        assert_eq!(
            effect(shimmer, shimmer.radius(), Phase::default(), still),
            Effect::None
        );
        let walking = Victim {
            moving: true,
            ..still
        };
        assert_eq!(
            effect(shimmer, shimmer.radius(), Phase::default(), walking),
            Effect::Kill
        );
    }

    #[test]
    fn harmless_anomalies_harm_no_one_and_the_cobweb_only_touches() {
        let anyone = standing(Vec2::ZERO);
        for kind in [AnomalyKind::BurningFluff, AnomalyKind::Shadow] {
            assert_eq!(
                effect(kind, kind.radius(), Phase::default(), anyone),
                Effect::None
            );
        }
        let web = effect(
            AnomalyKind::SilverCobweb,
            AnomalyKind::SilverCobweb.radius(),
            Phase::default(),
            anyone,
        );
        assert_eq!(web, Effect::Touch);
        let heat = effect(
            AnomalyKind::HeatPatch,
            AnomalyKind::HeatPatch.radius(),
            Phase::default(),
            anyone,
        );
        assert_eq!(heat, Effect::Scorch);
    }

    #[test]
    fn every_anomaly_lies_in_the_zone() {
        let terrain = Terrain::new();
        let all = placements(&terrain);
        assert!(
            all.iter()
                .all(|anomaly| crate::world::in_zone(anomaly.at.xz()))
        );
        // Every kind is somewhere.
        for kind in AnomalyKind::ALL {
            assert!(all.iter().any(|anomaly| anomaly.kind == kind), "{kind:?}");
        }
        // The bald guards the straight way from marker 27 to the Garage.
        let (last, _) = markers::marker(markers::MARKERS);
        // The last of the 13 rows before Chapter 4's.
        let bald = all.get(12).expect("the Garage's bald");
        assert_eq!(bald.kind, AnomalyKind::MosquitoBald);
        assert!(bald.at.xz().distance(last) < 122.0);
    }

    #[test]
    fn a_ghost_whirls_then_lies_calm() {
        let mut cycle = Cycle::default();
        assert!(!phase(&cycle, 5.0).calm);
        cycle.calm_until = 20.0 + GHOST_PERIOD - GHOST_ACTIVE;
        assert!(phase(&cycle, 30.0).calm);
        assert!(!phase(&cycle, cycle.calm_until + 1.0).calm);
    }

    /// Runs `find_killer` over `died`, and says which anomaly indices came out found.
    fn found_after(died: Died) -> Vec<u16> {
        let mut world = World::new();
        world.init_resource::<Messages<Died>>();
        for index in [3, 5] {
            world.spawn(Anomaly::new(AnomalyKind::MosquitoBald, index));
        }
        world.write_message(died);
        world
            .run_system_cached(find_killer)
            .expect("the system runs");
        world.flush();
        let found: Vec<u16> = world
            .query_filtered::<&Anomaly, With<Found>>()
            .iter(&world)
            .map(|anomaly| anomaly.index)
            .collect();
        // The death that finds it also shows its limits; no other does.
        let shown: Vec<u16> = world
            .query_filtered::<&Anomaly, With<Reveal>>()
            .iter(&world)
            .map(|anomaly| anomaly.index)
            .collect();
        assert_eq!(found, shown);
        found
    }

    fn death(who: Who, cause: Cause) -> Died {
        Died {
            who,
            cause,
            at: Vec3::ZERO,
        }
    }

    #[test]
    // map-find-tests: the stalker's own death in an anomaly puts it on the map.
    fn the_stalkers_death_in_an_anomaly_finds_it() {
        let bald = AnomalyKind::MosquitoBald;
        let killed = death(
            Who::Stalker,
            Cause::Anomaly {
                kind: bald,
                index: 5,
            },
        );
        assert_eq!(found_after(killed), vec![5]);
        // A cobweb's heart failure comes after the stalker left it: not found.
        let stopped = death(Who::Stalker, Cause::HeartFailure { index: 3 });
        assert!(found_after(stopped).is_empty());
    }

    #[test]
    // Another's death (crew, Arthur), or one by a gun, finds nothing.
    fn a_crew_members_or_other_death_finds_nothing() {
        let bald = AnomalyKind::MosquitoBald;
        for who in [Who::Arthur, Who::Kirill, Who::Tender] {
            let killed = death(
                who,
                Cause::Anomaly {
                    kind: bald,
                    index: 5,
                },
            );
            assert!(found_after(killed).is_empty(), "{who:?}");
        }
        assert!(found_after(death(Who::Stalker, Cause::Gun)).is_empty());
    }

    #[test]
    // The stalker's death is on the list the save keeps in the frame it is
    // read, so a Chapter 4 retry built from that list keeps the killer marked.
    fn the_killer_reaches_the_discoveries_and_survives_a_retry() {
        let mut app = App::new();
        app.add_message::<Died>()
            .add_message::<Respawn>()
            .add_message::<LoadSave>()
            .init_resource::<Discoveries>()
            .init_resource::<FrameCount>()
            .add_systems(Update, record_finds());
        app.world_mut()
            .spawn(Anomaly::new(AnomalyKind::MosquitoBald, 5));
        app.world_mut().write_message(death(
            Who::Stalker,
            Cause::Anomaly {
                kind: AnomalyKind::MosquitoBald,
                index: 5,
            },
        ));
        app.update();
        let discoveries = app.world().resource::<Discoveries>();
        assert!(discoveries.0.contains(&5), "recorded in the same frame");
        let retried = crate::save::retry(
            crate::save::new_game(&Terrain::new()),
            discoveries,
            &crate::world::Explored::default(),
            &crate::world::SitesFound::default(),
            &crate::zone::RemainsLog::default(),
        );
        assert_eq!(retried.found, vec![5]);
    }

    #[test]
    // map-find-tests: no find by distance, and none by the obvious kinds at start.
    fn nothing_is_found_at_the_start_or_by_walking_close() {
        let mut world = World::new();
        world.insert_resource(Terrain::new());
        world.spawn(ZoneRoot);
        world
            .run_system_cached(spawn_anomalies)
            .expect("the system runs");
        world.flush();
        let all = world.query::<&Anomaly>().iter(&world).count();
        assert!(all > 0);
        let found = world
            .query_filtered::<(), (With<Anomaly>, With<Found>)>()
            .iter(&world)
            .count();
        assert_eq!(found, 0, "not even the obvious kinds");
    }

    #[test]
    fn an_anomaly_missing_from_the_save_is_unfound() {
        let mut world = World::new();
        world.insert_resource(Discoveries([8].into()));
        let hidden = world
            .spawn((Anomaly::new(AnomalyKind::MosquitoBald, 7), Found))
            .id();
        let plain = world
            .spawn((Anomaly::new(AnomalyKind::MeatGrinder, 8), Found))
            .id();
        // A first run settles the finds: one made this very frame is kept.
        world
            .run_system_cached(restore_discoveries)
            .expect("the system runs");
        world.resource_mut::<Discoveries>().set_changed();
        world
            .run_system_cached(restore_discoveries)
            .expect("the system runs");
        world.flush();
        // The grinder is saved; the bald is not, and no kind stays found by itself.
        let hidden = world.entity(hidden);
        assert!(!hidden.contains::<Found>());
        assert!(world.entity(plain).contains::<Found>());
    }

    #[test]
    fn the_jelly_maims_a_walker_and_takes_one_lying_in_it() {
        let jelly = AnomalyKind::WitchsJelly;
        let walker = standing(Vec2::new(0.5, 0.0));
        let calm = Phase::default();
        assert_eq!(effect(jelly, jelly.radius(), calm, walker), Effect::Maim);
        let lying = Victim {
            low: true,
            ..walker
        };
        assert_eq!(effect(jelly, jelly.radius(), calm, lying), Effect::Kill);
        // The galosh sinks with whoever rides it.
        let galosh = Victim {
            living: false,
            ..walker
        };
        assert_eq!(effect(jelly, jelly.radius(), calm, galosh), Effect::Kill);
    }

    #[test]
    fn a_ghost_throws_down_the_prone_and_takes_the_standing() {
        let ghost = AnomalyKind::MerryGhost;
        let walker = standing(Vec2::new(1.0, 0.0));
        let whirling = Phase::default();
        assert_eq!(
            effect(ghost, ghost.radius(), whirling, walker),
            Effect::Kill
        );
        let prone = Victim {
            low: true,
            ..walker
        };
        assert_eq!(
            effect(ghost, ghost.radius(), whirling, prone),
            Effect::Shove
        );
        let calm = Phase {
            calm: true,
            ..whirling
        };
        assert_eq!(effect(ghost, ghost.radius(), calm, prone), Effect::None);
    }

    #[test]
    fn a_shove_throws_two_to_four_metres_and_clear_of_the_whirl() {
        let radius = AnomalyKind::MerryGhost.radius();
        for from in [Vec2::ZERO, Vec2::new(1.0, 0.5), Vec2::new(0.0, -3.4)] {
            let thrown = shove(from, radius);
            let reach = thrown.length();
            assert!(reach > 2.0 - 1e-4 && reach < 4.0 + 1e-4, "{from}: {thrown}");
            assert!((from + thrown).length() > radius, "{from}: out of it");
        }
    }

    #[test]
    fn a_prone_body_in_a_ghost_is_thrown_clear_alive() {
        let mut world = zone_with(AnomalyKind::MerryGhost);
        let arthur = arthur_at(&mut world, 1.0, Gait::Prone);
        assert!(judge_for(&mut world, 0.1).is_empty(), "no one died");
        let thrown = world.get::<Shoved>(arthur).expect("thrown").0;
        assert!(thrown.length() > 2.0 - 1e-4 && thrown.length() < 4.0 + 1e-4);
        world.insert_resource(Terrain::new());
        world.run_system_cached(throw_shoved).expect("runs");
        world.flush();
        let at = world.get::<Transform>(arthur).expect("alive").translation;
        assert!(at.xz().length() > AnomalyKind::MerryGhost.radius(), "{at}");
        assert!(world.get::<Shoved>(arthur).is_none(), "thrown once");
    }

    #[test]
    fn a_leg_in_the_jelly_limps_and_three_seconds_in_it_kill() {
        let mut world = zone_with(AnomalyKind::WitchsJelly);
        let arthur = arthur_at(&mut world, 0.5, Gait::Walk);
        assert!(judge_for(&mut world, 1.0).is_empty(), "a leg goes soft");
        assert!(world.get::<Maimed>(arthur).is_some());
        assert!(judge_for(&mut world, 1.5).is_empty(), "still in it");
        assert_eq!(judge_for(&mut world, 1.0), [Who::Arthur]);
    }

    /// Runs the jelly's judging and the death that follows it as the game
    /// does, for `seconds` in tenths: the motion a `Died` starts, its outcome
    /// at the beat, and the remains made from it.
    fn die_for(world: &mut World, seconds: f32) {
        use crate::player::{report_deaths, start_dying};
        for _ in 0..(seconds * 10.0).round() as usize {
            world
                .resource_mut::<Time>()
                .advance_by(std::time::Duration::from_millis(100));
            world.resource_mut::<DeathClock>().0 += 0.1;
            world
                .run_system_cached(trigger_anomalies)
                .expect("the system runs");
            world.run_system_cached(start_dying).expect("it runs");
            world.run_system_cached(report_deaths).expect("it runs");
            world
                .run_system_cached(super::super::remains::record_deaths)
                .expect("it runs");
            world.flush();
        }
    }

    #[test]
    // The jelly's maiming hands no outcome on, so it leaves no remains; the
    // kill that follows leaves its boot, at the row the jelly was placed in.
    fn a_maiming_leaves_no_remains_but_the_jelly_kill_leaves_a_boot() {
        use super::super::remains::{self, RemainsKind, RemainsLog};
        let mut world = zone_with(AnomalyKind::WitchsJelly);
        renumber(&mut world, 7);
        world.init_resource::<Messages<DeathOutcome>>();
        world.init_resource::<DeathClock>();
        world.init_resource::<RemainsLog>();
        let arthur = arthur_at(&mut world, 0.5, Gait::Walk);
        die_for(&mut world, 2.5);
        assert!(world.get::<Maimed>(arthur).is_some(), "the leg went soft");
        assert!(world.get::<Dying>(arthur).is_none(), "and no one died");
        assert!(world.resource::<RemainsLog>().records().is_empty());
        die_for(&mut world, 1.0);
        assert!(world.get::<Dying>(arthur).is_some(), "the jelly took him");
        die_for(&mut world, 2.5);
        let log = world.resource::<RemainsLog>();
        let [boot] = log.records() else {
            panic!("one record for one death: {:?}", log.records());
        };
        assert_eq!(boot.kind, RemainsKind::Boot);
        assert_eq!(boot.of, remains::Victim::Arthur);
        assert_eq!(boot.anomaly, 7);
    }

    #[test]
    fn stepping_out_of_the_jelly_keeps_the_limp_but_lets_it_go() {
        let mut world = zone_with(AnomalyKind::WitchsJelly);
        let arthur = arthur_at(&mut world, 0.5, Gait::Walk);
        assert!(judge_for(&mut world, 2.0).is_empty());
        world
            .get_mut::<Transform>(arthur)
            .expect("alive")
            .translation
            .x = 6.0;
        assert!(judge_for(&mut world, 3.0).is_empty(), "out of it");
        world
            .get_mut::<Transform>(arthur)
            .expect("alive")
            .translation
            .x = 0.5;
        assert!(judge_for(&mut world, 2.0).is_empty(), "a fresh count");
        assert!(world.get::<Maimed>(arthur).is_some(), "limping still");
    }

    #[test]
    fn lying_down_in_the_jelly_kills_at_once() {
        let mut world = zone_with(AnomalyKind::WitchsJelly);
        arthur_at(&mut world, 0.5, Gait::Prone);
        assert_eq!(judge_for(&mut world, 0.1), [Who::Arthur]);
    }

    fn crew_at(world: &mut World, who: Who, x: f32, gait: Gait) -> Entity {
        world
            .spawn((Mortal(who), Stride(gait), Transform::from_xyz(x, 0.0, 0.0)))
            .id()
    }

    #[test]
    fn the_crew_walking_into_a_bald_die_by_name() {
        for who in [Who::Kirill, Who::Tender] {
            let mut world = zone_with(AnomalyKind::MosquitoBald);
            crew_at(&mut world, who, 1.0, Gait::Walk);
            assert_eq!(judge_for(&mut world, 0.1), [who]);
        }
    }

    #[test]
    fn the_garage_cobweb_keeps_its_placement_row() {
        let rows = placements(&Terrain::new());
        let web = rows[GARAGE_COBWEB as usize];
        assert_eq!(web.kind, AnomalyKind::SilverCobweb);
        assert!(web.at.xz().distance(garage::canisters().xz()) < 0.01);
    }

    #[test]
    // Kirill's brush with the Garage's cobweb is the story's, and unexplained;
    // any other cobweb, or anyone else on that one, starts the heart's term.
    fn kirill_brushes_the_garage_cobweb_unharmed_but_no_other() {
        let mut world = zone_with(AnomalyKind::SilverCobweb);
        renumber(&mut world, GARAGE_COBWEB);
        let kirill = crew_at(&mut world, Who::Kirill, 0.3, Gait::Walk);
        let arthur = arthur_at(&mut world, -0.3, Gait::Walk);
        assert!(judge_for(&mut world, 0.2).is_empty());
        assert!(world.get::<HeartFailure>(kirill).is_none(), "the story's");
        assert!(world.get::<HeartFailure>(arthur).is_some());

        let mut world = zone_with(AnomalyKind::SilverCobweb);
        renumber(&mut world, 33);
        let kirill = crew_at(&mut world, Who::Kirill, 0.3, Gait::Walk);
        assert!(judge_for(&mut world, 0.2).is_empty());
        assert!(world.get::<HeartFailure>(kirill).is_some(), "any other web");
    }

    /// A world for `find_passage`: a shadow (row 1, 1.5 m across) at the
    /// origin and a cobweb (row 2, 1 m) at x = 100.
    fn passage_world() -> World {
        let mut world = World::new();
        world.init_resource::<Messages<Respawn>>();
        world.init_resource::<Messages<LoadSave>>();
        world.init_resource::<FrameCount>();
        for (kind, index, x) in [
            (AnomalyKind::Shadow, 1, 0.0),
            (AnomalyKind::SilverCobweb, 2, 100.0),
        ] {
            world.spawn((
                Anomaly::new(kind, index),
                GlobalTransform::from_xyz(x, 0.0, 0.0),
            ));
        }
        world
    }

    /// The stalker on foot at `at`.
    fn walker(world: &mut World, at: Vec3) -> Entity {
        world
            .spawn((Player::default(), Transform::from_translation(at)))
            .id()
    }

    /// Runs `find_passage` for one frame, and says which rows are found so far.
    fn pass(world: &mut World) -> Vec<u16> {
        world.resource_mut::<FrameCount>().0 += 1;
        world
            .run_system_cached(find_passage)
            .expect("the system runs");
        world.flush();
        let mut rows: Vec<u16> = world
            .query_filtered::<&Anomaly, With<Found>>()
            .iter(world)
            .map(|anomaly| anomaly.index)
            .collect();
        rows.sort_unstable();
        rows
    }

    fn move_to(world: &mut World, body: Entity, at: Vec3) {
        world
            .entity_mut(body)
            .insert(Transform::from_translation(at));
    }

    fn moving_galosh() -> Galosh {
        let mut galosh = Galosh::default();
        galosh.under_way = true;
        galosh
    }

    /// What a stalker at the wheel of `hull` finds rolling from x = -3 to
    /// x = 3 over the shadow, their own body far from the road.
    fn found_driving(hull: impl Bundle) -> Vec<u16> {
        let mut world = passage_world();
        let vehicle = world
            .spawn((hull, Transform::from_xyz(-3.0, 0.0, 0.0)))
            .id();
        world.spawn((
            Player::default(),
            Transform::from_xyz(500.0, 0.0, 500.0),
            Driving(vehicle),
        ));
        pass(&mut world);
        move_to(&mut world, vehicle, Vec3::new(3.0, 0.0, 0.0));
        pass(&mut world)
    }

    #[test]
    // map-passover: the stalker's own place inside an anomaly finds it; a
    // place beside its edge finds nothing.
    fn standing_in_an_anomaly_finds_it_and_beside_its_edge_finds_nothing() {
        let mut world = passage_world();
        let stalker = walker(&mut world, Vec3::new(1.6, 0.0, 0.0));
        assert!(pass(&mut world).is_empty(), "0.1 m outside the 1.5 m edge");
        move_to(&mut world, stalker, Vec3::new(1.4, 0.0, 0.0));
        assert_eq!(pass(&mut world), vec![1]);
    }

    #[test]
    // map-passover: a step whose ends both lie outside still finds what the
    // path between them crosses; a path beside the edge finds nothing.
    fn a_path_across_a_small_anomaly_between_two_frames_finds_it() {
        let mut world = passage_world();
        let corners = [
            Vec3::new(-3.0, 0.0, 1.6),
            Vec3::new(3.0, 0.0, 1.6),
            Vec3::new(3.0, 0.0, -1.6),
            Vec3::new(-3.0, 0.0, -1.6),
            Vec3::new(-3.0, 0.0, 0.0),
        ];
        let stalker = walker(&mut world, corners[0]);
        for corner in corners {
            move_to(&mut world, stalker, corner);
            assert!(
                pass(&mut world).is_empty(),
                "round it, 0.1 m beside {corner}"
            );
        }
        move_to(&mut world, stalker, Vec3::new(3.0, 0.0, 0.0));
        assert_eq!(pass(&mut world), vec![1], "6 m between two frames");
    }

    #[test]
    // map-passover: the hull of a moving vehicle the stalker drives finds it,
    // by the hull's own place; a parked car, an idle boat, a wreck that holds
    // its crew and one hanging from the helicopter find nothing.
    fn a_driven_moving_hull_finds_it_and_a_parked_wrecked_or_slung_one_does_not() {
        assert_eq!(found_driving(moving_galosh()), vec![1]);
        assert!(found_driving(Vehicle::default()).is_empty(), "parked car");
        assert!(found_driving(Galosh::default()).is_empty(), "idle boat");
        let wreck = (moving_galosh(), Stranded(AnomalyKind::WitchsJelly));
        assert!(found_driving(wreck).is_empty(), "a wreck");
        assert!(found_driving((moving_galosh(), Slung)).is_empty(), "slung");
    }

    #[test]
    fn a_driven_hull_still_finds_what_it_crosses_as_it_comes_to_a_stop() {
        let mut world = passage_world();
        let hull = world
            .spawn((moving_galosh(), Transform::from_xyz(-3.0, 0.0, 0.0)))
            .id();
        world.spawn((Player::default(), Transform::default(), Driving(hull)));
        assert!(pass(&mut world).is_empty());

        world.get_mut::<Galosh>(hull).unwrap().under_way = false;
        move_to(&mut world, hull, Vec3::new(3.0, 0.0, 0.0));
        assert_eq!(pass(&mut world), vec![1]);
    }

    #[test]
    fn a_galosh_finds_a_low_anomaly_only_if_its_hull_enters() {
        let mut world = passage_world();
        let hull = world
            .spawn((moving_galosh(), Transform::from_xyz(-3.0, 5.0, 0.0)))
            .id();
        world.spawn((Player::default(), Transform::default(), Driving(hull)));
        assert!(pass(&mut world).is_empty());

        move_to(&mut world, hull, Vec3::new(3.0, 5.0, 0.0));
        assert!(
            pass(&mut world).is_empty(),
            "the hull passes over its reach"
        );

        move_to(&mut world, hull, Vec3::new(3.0, 0.0, 0.0));
        assert!(pass(&mut world).is_empty(), "the hull descends beside it");
        move_to(&mut world, hull, Vec3::new(-3.0, 0.0, 0.0));
        assert_eq!(pass(&mut world), vec![1], "the low pass crosses it");
    }

    #[test]
    // map-passover: the cobweb is left out of the passage: finding it would
    // give the heart failure's death away. Every other kind counts.
    fn the_cobweb_is_left_out_of_the_passage() {
        let mut world = passage_world();
        walker(&mut world, Vec3::new(100.0, 0.0, 0.0));
        assert!(pass(&mut world).is_empty());
        for kind in AnomalyKind::ALL {
            assert_eq!(passage_finds(kind), kind != AnomalyKind::SilverCobweb);
        }
    }

    #[test]
    // map-passover: only the stalker's own passage counts: Arthur, a crew
    // member, a creature (any body that is not the stalker) finds nothing, and
    // neither does the Zone without a stalker.
    fn creatures_and_the_crew_passing_find_nothing() {
        // Each case has exactly one body, so a lost `With<Player>` would find it.
        let bodies: [fn(&mut World) -> Entity; 4] = [
            |world| arthur_at(world, 0.0, Gait::Walk),
            |world| crew_at(world, Who::Kirill, 0.3, Gait::Walk),
            |world| world.spawn(Transform::default()).id(),
            |world| {
                world
                    .spawn((Player::default(), Slung, Transform::default()))
                    .id()
            },
        ];
        for spawn in bodies {
            let mut world = passage_world();
            assert!(pass(&mut world).is_empty(), "no stalker at all");
            let body = spawn(&mut world);
            for step in 0..3 {
                move_to(
                    &mut world,
                    body,
                    Vec3::new(-3.0 + 3.0 * step as f32, 0.0, 0.0),
                );
                assert!(pass(&mut world).is_empty());
            }
        }
    }

    #[test]
    // map-passover: a step beyond one frame's travel (a load, a lift), a
    // respawn and a change of ride are not travel: no segment joins them.
    fn a_jump_a_respawn_or_a_change_of_ride_is_not_travel() {
        let mut world = passage_world();
        let stalker = walker(&mut world, Vec3::new(-30.0, 0.0, 0.0));
        pass(&mut world);
        move_to(&mut world, stalker, Vec3::new(30.0, 0.0, 0.0));
        assert!(pass(&mut world).is_empty(), "60 m crosses it, but jumps");

        let mut world = passage_world();
        let stalker = walker(&mut world, Vec3::new(-3.0, 0.0, 0.0));
        pass(&mut world);
        world.write_message(Respawn);
        move_to(&mut world, stalker, Vec3::new(3.0, 0.0, 0.0));
        assert!(pass(&mut world).is_empty(), "set down at the far side");
        // The frame after a respawn only seeds the next segment.
        assert!(pass(&mut world).is_empty(), "seeded at the far side");
        move_to(&mut world, stalker, Vec3::new(-3.0, 0.0, 0.0));
        assert_eq!(pass(&mut world), vec![1], "travel resumes after it");

        let mut world = passage_world();
        let stalker = walker(&mut world, Vec3::new(-3.0, 0.0, 0.0));
        pass(&mut world);
        let boat = world
            .spawn((moving_galosh(), Transform::from_xyz(3.0, 0.0, 0.0)))
            .id();
        world.entity_mut(stalker).insert(Driving(boat));
        assert!(pass(&mut world).is_empty(), "boarding is not a crossing");
        move_to(&mut world, boat, Vec3::new(-3.0, 0.0, 0.0));
        assert_eq!(pass(&mut world), vec![1], "then the moving hull crosses");

        // A pause runs no frame of the system: a load made then is a jump.
        let mut world = passage_world();
        let stalker = walker(&mut world, Vec3::new(-3.0, 0.0, 0.0));
        pass(&mut world);
        world.resource_mut::<FrameCount>().0 += 40;
        move_to(&mut world, stalker, Vec3::new(3.0, 0.0, 0.0));
        assert!(pass(&mut world).is_empty(), "frames passed unseen");
    }

    #[test]
    // map-passover: a pass is kept by the save like any find, never taken
    // back by a later frame, and is not an anomaly going off.
    fn a_pass_is_recorded_for_the_save_and_never_counts_as_triggered() {
        let mut app = App::new();
        app.add_message::<Died>()
            .add_message::<Respawn>()
            .add_message::<LoadSave>()
            .init_resource::<Discoveries>()
            .init_resource::<super::super::ZoneRun>()
            .init_resource::<FrameCount>()
            .add_systems(Update, record_finds());
        let shadow = app
            .world_mut()
            .spawn((
                Anomaly::new(AnomalyKind::Shadow, 1),
                GlobalTransform::default(),
            ))
            .id();
        let stalker = walker(app.world_mut(), Vec3::new(0.5, 0.0, 0.0));
        app.update();
        assert_eq!(app.world().resource::<Discoveries>().0, [1].into());
        move_to(app.world_mut(), stalker, Vec3::new(40.0, 0.0, 0.0));
        app.update();
        app.update();
        assert!(app.world().entity(shadow).contains::<Found>());
        assert_eq!(app.world().resource::<Discoveries>().0, [1].into());
        let run = app.world().resource::<super::super::ZoneRun>();
        assert_eq!(run.anomalies_triggered, 0, "the HUD counts what went off");
        let retried = crate::save::retry(
            crate::save::new_game(&Terrain::new()),
            app.world().resource::<Discoveries>(),
            &crate::world::Explored::default(),
            &crate::world::SitesFound::default(),
            &crate::zone::RemainsLog::default(),
        );
        assert_eq!(retried.found, vec![1]);
    }
}
