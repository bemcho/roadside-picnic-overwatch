//! What the Zone leaves of its victims: one record per victim-remains
//! group, kept in the save (`save/progress.rs`, the `remains` lines) so a
//! death stays visible after a retry or a reload. The mutants and machines
//! the anomalies take lie in the same log as bodies (`CreatureBody`), capped
//! per anomaly apart from the victim groups, and the mutants taken for good
//! are kept by their spawn slot (`fallen`) so a load never brings one back.
//! Seeded remains, the earlier stalkers' leftovers at each anomaly, come
//! from the placement table and are never saved.

pub(crate) mod seeded;

use std::collections::BTreeSet;

use bevy::prelude::*;

use super::AnomalyKind;
use super::senses::WildlifeTaken;
use crate::player::{Cause, DeathOutcome, Who};
use crate::world::CreatureKind;

/// At most this many victim groups are kept; the oldest goes first.
pub(crate) const REMAINS_CAP: usize = 24;
/// At most this many mutant carcasses, and machine wrecks, lie in one
/// anomaly; the oldest sinks out first.
pub(crate) const CARCASSES_PER_ANOMALY: usize = 3;
pub(crate) const SCRAP_PER_ANOMALY: usize = 2;
/// At most this many carcasses, and wrecks, lie in the whole Zone, so the
/// save and the rigs drawn stay bounded however long the game runs (the
/// mutants are a fixed few dozen; the machines' waves never end). Each
/// class is capped alone: wrecks never push a carcass out.
pub(crate) const CARCASS_CAP: usize = 48;
pub(crate) const SCRAP_CAP: usize = 24;

/// What the remains are: which mesh or decal rebuilds them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RemainsKind {
    /// A bald's pressed, decal-thin silhouette with its star-shaped stain.
    Silhouette,
    /// A grinder's twisted black candle, its smear and two flung boots.
    Candle,
    /// The softened boot a jelly leaves at its rim.
    Boot,
    /// A ghost's victim, splayed among scattered gear.
    Body,
    /// Lightning's fern-shaped scorch and smoking boots.
    Scorch,
    /// Heat's ash-grey outline on crumbling grass.
    Ash,
    /// Gear alone: what Red leaves once he wakes at the hangar.
    Gear,
    /// A vehicle the Zone deformed.
    Wreck,
    /// A mutant's carcass, posed by the anomaly that took it.
    Carcass,
    /// One of the Zone's machines, wrecked by the anomaly that took it.
    Scrap,
}

/// Who or what the remains were.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Victim {
    Red,
    Arthur,
    Car,
    Galosh,
    Carrier,
    Patrol,
    /// A mutant or a machine, by species.
    Creature(CreatureKind),
}

/// How an anomaly leaves a body it took, by its kind: as `hulls`' wreck
/// rules bend a hull (`wreck::Deformation::choose`), a bald presses it flat,
/// a jelly half sinks it, heat and a bolt scorch it, a grinder wrings it;
/// any other kind fells it where it stood.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Pose {
    Felled,
    Flattened,
    HalfSunk,
    Scorched,
    Wrung,
}

impl Pose {
    pub const ALL: [Self; 5] = [
        Self::Felled,
        Self::Flattened,
        Self::HalfSunk,
        Self::Scorched,
        Self::Wrung,
    ];

    /// How `kind` leaves what it takes.
    pub(crate) fn of(kind: AnomalyKind) -> Self {
        match kind {
            AnomalyKind::MosquitoBald => Self::Flattened,
            AnomalyKind::WitchsJelly => Self::HalfSunk,
            AnomalyKind::HeatPatch | AnomalyKind::Lightning => Self::Scorched,
            AnomalyKind::MeatGrinder => Self::Wrung,
            _ => Self::Felled,
        }
    }

    /// Its number in a saved record's shape.
    fn code(self) -> f32 {
        Self::ALL.iter().position(|pose| *pose == self).unwrap_or(0) as f32
    }

    fn from_code(code: f32) -> Option<Self> {
        Self::ALL.into_iter().find(|pose| pose.code() == code)
    }
}

/// A mutant or a machine an anomaly took, lying where it fell.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct CreatureBody {
    pub species: CreatureKind,
    /// The anomaly that took it, by placement index.
    pub anomaly: u16,
    pub at: Vec2,
    pub yaw: f32,
    /// 1 lies on its right side (model +X), -1 on its left.
    pub side: f32,
    pub pose: Pose,
    /// A walking creature's spawn slot, the one it never comes back to; a machine,
    /// sent in a wave, has none.
    pub slot: Option<u16>,
}

impl CreatureBody {
    /// What `taken` says of the body: where it lies and what took it,
    /// lying on its right side, unturned, posed as its anomaly leaves it.
    pub(crate) fn taken(taken: &WildlifeTaken) -> Self {
        Self {
            species: taken.species,
            anomaly: taken.index,
            at: taken.at.xz(),
            yaw: 0.0,
            side: 1.0,
            pose: Pose::of(taken.kind),
            slot: None,
        }
    }

    /// Its record under `id`: a carcass's shape is `side pose slot`, a
    /// wreck's `side pose`.
    pub(crate) fn record(self, id: u64) -> RemainsRecord {
        let mut shape = vec![self.side.signum(), self.pose.code()];
        shape.extend(self.slot.map(f32::from));
        RemainsRecord {
            id,
            kind: match self.slot {
                Some(_) => RemainsKind::Carcass,
                None => RemainsKind::Scrap,
            },
            anomaly: usize::from(self.anomaly),
            of: Victim::Creature(self.species),
            at: self.at,
            yaw: self.yaw,
            shape,
        }
    }

    /// The body `record` keeps, if it is one.
    pub(crate) fn of(record: &RemainsRecord) -> Option<Self> {
        let Victim::Creature(species) = record.of else {
            return None;
        };
        let (side, pose, slot) = match (record.kind, record.shape.as_slice()) {
            (RemainsKind::Carcass, [side, pose, slot]) => (side, pose, Some(whole(*slot)?)),
            (RemainsKind::Scrap, [side, pose]) => (side, pose, None),
            _ => return None,
        };
        Some(Self {
            species,
            anomaly: u16::try_from(record.anomaly).ok()?,
            at: record.at,
            yaw: record.yaw,
            side: if *side < 0.0 { -1.0 } else { 1.0 },
            pose: Pose::from_code(*pose)?,
            slot,
        })
    }
}

/// `value` as a slot number, if it is one.
fn whole(value: f32) -> Option<u16> {
    (value.fract() == 0.0 && (0.0..=f32::from(u16::MAX)).contains(&value)).then_some(value as u16)
}

/// One victim-remains group, as saved.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RemainsRecord {
    /// Unique and stable across saves, loads and retries, and given in
    /// creation order: a higher id is a younger group.
    pub id: u64,
    pub kind: RemainsKind,
    /// The anomaly that made them, by placement index.
    pub anomaly: usize,
    pub of: Victim,
    /// Where they lie (x, z); the ground gives the height.
    pub at: Vec2,
    pub yaw: f32,
    /// The pose or deformation that rebuilds them, read by `kind`; finite
    /// numbers, empty where the kind needs none.
    pub shape: Vec<f32>,
}

impl RemainsRecord {
    /// Arthur's candle at a grinder survives retries even when he falls differently.
    fn arthur_candle_row(&self) -> Option<usize> {
        (self.of == Victim::Arthur && self.kind == RemainsKind::Candle).then_some(self.anomaly)
    }

    /// The same remains, whatever id they were given: how a retry knows a
    /// group both logs hold.
    fn same_as(&self, other: &Self) -> bool {
        Self {
            id: other.id,
            ..self.clone()
        } == *other
    }

    /// What it counts against: the victim groups' cap, or the bodies' caps
    /// at its anomaly and across the Zone.
    fn class(&self) -> Class {
        match self.kind {
            RemainsKind::Carcass => Class::Carcass(self.anomaly),
            RemainsKind::Scrap => Class::Scrap(self.anomaly),
            _ => Class::Group,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    Group,
    Carcass(usize),
    Scrap(usize),
}

/// The victim groups and creature bodies the Zone keeps, oldest first, each
/// within its caps, and the mutants taken for good.
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub(crate) struct RemainsLog {
    records: Vec<RemainsRecord>,
    /// The spawn slots of the mutants the anomalies took: they never come
    /// back, lying or long sunk out.
    fallen: BTreeSet<u16>,
}

impl RemainsLog {
    /// The groups kept, oldest first.
    pub fn records(&self) -> &[RemainsRecord] {
        &self.records
    }

    /// The bodies of the mutants and machines kept, with their ids.
    pub fn bodies(&self) -> impl Iterator<Item = (u64, CreatureBody)> + '_ {
        self.records
            .iter()
            .filter_map(|record| Some((record.id, CreatureBody::of(record)?)))
    }

    /// The mutants taken for good, by spawn slot.
    pub fn fallen(&self) -> &BTreeSet<u16> {
        &self.fallen
    }

    /// Marks the mutant in `slot` taken for good.
    pub fn fall(&mut self, slot: u16) {
        self.fallen.insert(slot);
    }

    /// The id the next group made takes: younger than any kept.
    pub fn next_id(&self) -> u64 {
        self.records
            .last()
            .map_or(0, |youngest| youngest.id.saturating_add(1))
    }

    /// Lays `body` as the youngest, its mutant fallen for good; the oldest
    /// at its anomaly, or in the Zone, sinks out past the caps. Returns its id.
    pub fn lay(&mut self, body: CreatureBody) -> u64 {
        let id = self.next_id();
        if let Some(slot) = body.slot {
            self.fall(slot);
        }
        self.insert(body.record(id));
        id
    }

    /// Keeps `record` if its id is new and it is the first Arthur candle at
    /// its grinder, then drops the oldest of its class beyond the caps.
    /// An evicted group never comes back from an older copy of the log.
    /// Returns whether the record is kept.
    pub fn insert(&mut self, record: RemainsRecord) -> bool {
        if let Some(row) = record.arthur_candle_row()
            && self
                .records
                .iter()
                .any(|kept| kept.arthur_candle_row() == Some(row))
        {
            return false;
        }
        let id = record.id;
        let class = record.class();
        let Err(at) = self.records.binary_search_by_key(&id, |kept| kept.id) else {
            return false;
        };
        self.records.insert(at, record);
        match class {
            Class::Group => self.keep_youngest(REMAINS_CAP, |kept| kept == Class::Group),
            Class::Carcass(_) => {
                self.keep_youngest(CARCASSES_PER_ANOMALY, |kept| kept == class);
                self.keep_youngest(CARCASS_CAP, |kept| matches!(kept, Class::Carcass(_)));
            }
            Class::Scrap(_) => {
                self.keep_youngest(SCRAP_PER_ANOMALY, |kept| kept == class);
                self.keep_youngest(SCRAP_CAP, |kept| matches!(kept, Class::Scrap(_)));
            }
        }
        self.records
            .binary_search_by_key(&id, |kept| kept.id)
            .is_ok()
    }

    /// The log a save's lines hold, whatever order they stand in: the ids
    /// normalised to creation order, each grinder's Arthur candle folded into
    /// the first one laid, and only then the caps, so an old save holding two
    /// candles at one grinder reads back as the game now keeps it and the cap
    /// evicts the same groups whichever order the lines came in.
    pub fn restored(records: impl IntoIterator<Item = RemainsRecord>) -> Self {
        let mut records: Vec<RemainsRecord> = records.into_iter().collect();
        // A stable sort: two lines under one id keep the save's order, and
        // `insert` keeps the first of them.
        records.sort_by_key(|record| record.id);
        let mut candle_rows = BTreeSet::new();
        records.retain(|record| match record.arthur_candle_row() {
            Some(row) => candle_rows.insert(row),
            None => true,
        });
        let mut log = Self::default();
        for record in records {
            log.insert(record);
        }
        log
    }

    /// Drops the oldest records `of` a class until `cap` are left.
    fn keep_youngest(&mut self, cap: usize, of: impl Fn(Class) -> bool) {
        let count = self.records.iter().filter(|kept| of(kept.class())).count();
        let mut excess = count.saturating_sub(cap);
        self.records.retain(|kept| {
            let drop = excess > 0 && of(kept.class());
            excess -= usize::from(drop);
            !drop
        });
    }

    /// The log a retry loads: `newest`'s, with what only `live` holds (the
    /// fatal try's groups and bodies) added as younger ones, renumbered past
    /// `newest`'s ids so none collides, and the mutants either took. A group
    /// both hold is kept once, so merging again adds nothing.
    pub fn merged(newest: &Self, live: &Self) -> Self {
        let mut merged = newest.clone();
        merged.fallen.extend(live.fallen.iter().copied());
        for record in &live.records {
            if merged.records.iter().any(|kept| kept.same_as(record)) {
                continue;
            }
            let id = merged.next_id();
            merged.insert(RemainsRecord {
                id,
                ..record.clone()
            });
        }
        merged
    }
}

/// What an anomaly of `kind` leaves of a body it killed; the kinds that do
/// not kill, and the shimmer (whose death the table gives no remains),
/// leave none.
pub(crate) fn anomaly_remains(kind: AnomalyKind) -> Option<RemainsKind> {
    match kind {
        AnomalyKind::MosquitoBald => Some(RemainsKind::Silhouette),
        AnomalyKind::MeatGrinder => Some(RemainsKind::Candle),
        AnomalyKind::WitchsJelly => Some(RemainsKind::Boot),
        AnomalyKind::MerryGhost => Some(RemainsKind::Body),
        AnomalyKind::Lightning => Some(RemainsKind::Scorch),
        AnomalyKind::HeatPatch => Some(RemainsKind::Ash),
        AnomalyKind::CrawlingShimmer
        | AnomalyKind::SilverCobweb
        | AnomalyKind::BurningFluff
        | AnomalyKind::Shadow => None,
    }
}

/// What a death leaves, and of whom: Arthur the kind his killer's table row
/// gives; Red, who wakes at the hangar, gear alone; the other story
/// characters and the deaths no anomaly caused, nothing.
pub(crate) fn remains_of(who: Who, cause: Cause) -> Option<(RemainsKind, Victim)> {
    let kind = match cause {
        Cause::Anomaly { kind, .. } => anomaly_remains(kind)?,
        Cause::HeartFailure { .. } | Cause::Mutant | Cause::Gun | Cause::Other => return None,
    };
    match who {
        Who::Stalker => Some((RemainsKind::Gear, Victim::Red)),
        Who::Arthur => Some((kind, Victim::Arthur)),
        Who::Kirill | Who::Tender => None,
    }
}

/// The record `outcome` leaves under `id`, if its death leaves any: where
/// the body came to rest, the way it lay, and the row of the anomaly that
/// killed it, as the cause names it.
pub(crate) fn death_record(outcome: &DeathOutcome, id: u64) -> Option<RemainsRecord> {
    let (kind, of) = remains_of(outcome.who, outcome.cause)?;
    let Cause::Anomaly { index, .. } = outcome.cause else {
        return None;
    };
    Some(RemainsRecord {
        id,
        kind,
        anomaly: usize::from(index),
        of,
        at: outcome.position.xz(),
        yaw: outcome.yaw,
        shape: Vec::new(),
    })
}

/// Lays the remains of every person's death, once the death motion has
/// handed its outcome on: seconds before the death splash's retry or load,
/// which carry the log on (`RemainsLog::merged`), so each is laid once.
pub(crate) fn record_deaths(
    mut outcomes: MessageReader<DeathOutcome>,
    mut log: ResMut<RemainsLog>,
) {
    for outcome in outcomes.read() {
        let id = log.next_id();
        let Some(record) = death_record(outcome, id) else {
            continue;
        };
        let (kind, of, at, anomaly) = (record.kind, record.of, record.at, record.anomaly);
        if !log.insert(record) {
            continue;
        }
        // The only trace of a laid record before the next autosave.
        info!(
            "Remains laid: {} of {} at ({:.1}, {:.1}), anomaly {}, id {id}",
            kind.word(),
            of.word(),
            at.x,
            at.y,
            anomaly,
        );
    }
}

impl RemainsKind {
    pub const ALL: [Self; 10] = [
        Self::Silhouette,
        Self::Candle,
        Self::Boot,
        Self::Body,
        Self::Scorch,
        Self::Ash,
        Self::Gear,
        Self::Wreck,
        Self::Carcass,
        Self::Scrap,
    ];

    /// Its word in the save.
    pub fn word(self) -> &'static str {
        match self {
            Self::Silhouette => "silhouette",
            Self::Candle => "candle",
            Self::Boot => "boot",
            Self::Body => "body",
            Self::Scorch => "scorch",
            Self::Ash => "ash",
            Self::Gear => "gear",
            Self::Wreck => "wreck",
            Self::Carcass => "carcass",
            Self::Scrap => "scrap",
        }
    }

    pub fn from_word(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.word() == word)
    }
}

impl Victim {
    /// The people and vehicles; a creature goes by its species.
    pub const NAMED: [Self; 6] = [
        Self::Red,
        Self::Arthur,
        Self::Car,
        Self::Galosh,
        Self::Carrier,
        Self::Patrol,
    ];

    /// Its word in the save.
    pub fn word(self) -> &'static str {
        match self {
            Self::Red => "red",
            Self::Arthur => "arthur",
            Self::Car => "car",
            Self::Galosh => "galosh",
            Self::Carrier => "carrier",
            Self::Patrol => "patrol",
            Self::Creature(species) => species.word(),
        }
    }

    pub fn from_word(word: &str) -> Option<Self> {
        Self::NAMED
            .into_iter()
            .find(|victim| victim.word() == word)
            .or_else(|| CreatureKind::from_word(word).map(Self::Creature))
    }
}

#[cfg(test)]
/// A group of `id`, Red's gear at the anomaly placed `id` from the start.
pub(crate) fn sample_record(id: u64) -> RemainsRecord {
    RemainsRecord {
        id,
        kind: RemainsKind::Gear,
        anomaly: id as usize,
        of: Victim::Red,
        at: Vec2::new(-120.5, 64.25),
        yaw: 1.5,
        shape: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(log: &RemainsLog) -> Vec<u64> {
        log.records().iter().map(|record| record.id).collect()
    }

    #[test]
    fn the_cap_evicts_the_oldest_whatever_the_order() {
        let mut ascending = RemainsLog::default();
        for id in 0..30 {
            ascending.insert(sample_record(id));
        }
        assert_eq!(ids(&ascending), (6..30).collect::<Vec<_>>());
        // The same groups in another order leave the same log.
        let mut shuffled = RemainsLog::default();
        for id in (0..30).rev().chain([12, 3, 29]) {
            shuffled.insert(sample_record(id));
        }
        assert_eq!(shuffled, ascending);
        assert_eq!(ascending.next_id(), 30);
    }

    #[test]
    fn an_evicted_or_kept_group_is_not_added_again() {
        let mut log = RemainsLog::default();
        for id in 0..REMAINS_CAP as u64 {
            assert!(log.insert(sample_record(id)));
        }
        assert!(log.insert(sample_record(40)), "a younger group is kept");
        assert!(!log.insert(sample_record(0)), "the evicted stays gone");
        let mut moved = sample_record(5);
        moved.at = Vec2::ZERO;
        assert!(!log.insert(moved), "a kept id is not added twice");
        assert_eq!(log.records().len(), REMAINS_CAP);
        assert_eq!(log.records()[4], sample_record(5));
    }

    /// Arthur's candle at `row`, laid under `id` at `at` and `yaw`.
    fn candle(id: u64, row: usize, at: Vec2, yaw: f32) -> RemainsRecord {
        RemainsRecord {
            id,
            kind: RemainsKind::Candle,
            anomaly: row,
            of: Victim::Arthur,
            at,
            yaw,
            shape: Vec::new(),
        }
    }

    #[test]
    // An old save may hold a second candle at a grinder, laid before retries
    // stopped adding one: reading it keeps the first laid, with its pose,
    // whichever order the lines stand in.
    fn restored_folds_duplicate_candles_into_the_first_laid_whatever_the_line_order() {
        let original = candle(3, 41, Vec2::new(12.0, -300.75), -0.25);
        let retry = candle(9, 41, Vec2::new(13.5, -298.25), 1.0);
        let gear = sample_record(5);
        let forward = RemainsLog::restored([gear.clone(), original.clone(), retry.clone()]);
        let backward = RemainsLog::restored([retry, original.clone(), gear.clone()]);
        assert_eq!(forward, backward);
        assert_eq!(forward.records(), [original, gear]);
        assert_eq!(forward.next_id(), 6, "the ids keep their creation order");
    }

    #[test]
    // The pair is folded before the caps see it: the duplicate never fills a
    // place a real group would hold, and when the cap takes the original laid
    // candle it leaves none at that grinder, not the retry's.
    fn restored_folds_candles_before_the_cap_evicts() {
        let lines: Vec<RemainsRecord> = (0..REMAINS_CAP as u64 + 3)
            .map(|id| match id {
                0 => candle(0, 41, Vec2::new(12.0, -300.75), -0.25),
                id if id == REMAINS_CAP as u64 + 2 => candle(id, 41, Vec2::new(13.5, -298.25), 1.0),
                id => sample_record(id),
            })
            .collect();
        let mut shuffled = lines.clone();
        shuffled.rotate_left(11);
        let restored = RemainsLog::restored(lines);
        assert_eq!(restored, RemainsLog::restored(shuffled));
        assert_eq!(
            ids(&restored),
            (2..REMAINS_CAP as u64 + 2).collect::<Vec<_>>(),
            "the two oldest, the candle among them, went first"
        );
        assert!(
            restored
                .records()
                .iter()
                .all(|record| record.arthur_candle_row().is_none()),
            "the retry laid no candle at an evicted grinder's row"
        );
    }

    fn mutt(slot: u16, anomaly: u16) -> CreatureBody {
        CreatureBody {
            species: CreatureKind::Mutt,
            anomaly,
            at: Vec2::new(-310.25, 42.5 + f32::from(slot)),
            yaw: 0.75,
            side: -1.0,
            pose: Pose::Flattened,
            slot: Some(slot),
        }
    }

    fn stag(anomaly: u16) -> CreatureBody {
        CreatureBody {
            species: CreatureKind::Mechastag,
            pose: Pose::Wrung,
            slot: None,
            ..mutt(0, anomaly)
        }
    }

    #[test]
    fn a_body_reads_back_from_its_record() {
        for body in [mutt(17, 4), stag(9)] {
            let record = body.record(3);
            assert_eq!(CreatureBody::of(&record), Some(body));
        }
        assert_eq!(mutt(17, 4).record(3).kind, RemainsKind::Carcass);
        assert_eq!(stag(9).record(3).kind, RemainsKind::Scrap);
        assert_eq!(CreatureBody::of(&sample_record(2)), None, "Red's gear");
        let mut torn = mutt(17, 4).record(3);
        torn.shape = vec![1.0, 1.5, 17.0];
        assert_eq!(CreatureBody::of(&torn), None, "no such pose");
        torn.shape = vec![1.0, 1.0, 2.5];
        assert_eq!(CreatureBody::of(&torn), None, "no such slot");
    }

    #[test]
    // As the hull rules bend a hull, so the anomalies pose a body.
    fn each_anomaly_poses_its_body_by_its_kind() {
        for kind in AnomalyKind::ALL {
            let expected = match kind {
                AnomalyKind::MosquitoBald => Pose::Flattened,
                AnomalyKind::WitchsJelly => Pose::HalfSunk,
                AnomalyKind::HeatPatch | AnomalyKind::Lightning => Pose::Scorched,
                AnomalyKind::MeatGrinder => Pose::Wrung,
                _ => Pose::Felled,
            };
            assert_eq!(Pose::of(kind), expected, "{kind:?}");
        }
        for pose in Pose::ALL {
            assert_eq!(Pose::from_code(pose.code()), Some(pose));
        }
    }

    #[test]
    // Three carcasses and two wrecks lie in one anomaly: the oldest sinks
    // out first, and the mutant it was stays fallen. Victim groups are
    // capped apart, so bodies never push out Red's gear.
    fn each_anomaly_keeps_its_youngest_bodies_and_the_fallen_stay_fallen() {
        let mut log = RemainsLog::default();
        log.insert(sample_record(0));
        let carcasses: Vec<u64> = (1..=4).map(|slot| log.lay(mutt(slot, 7))).collect();
        let wrecks: Vec<u64> = (0..3).map(|_| log.lay(stag(7))).collect();
        log.lay(mutt(9, 8));
        let kept = |log: &RemainsLog, of: RemainsKind, anomaly: usize| -> Vec<u64> {
            log.records()
                .iter()
                .filter(|r| r.kind == of && r.anomaly == anomaly)
                .map(|r| r.id)
                .collect()
        };
        assert_eq!(kept(&log, RemainsKind::Carcass, 7), carcasses[1..]);
        assert_eq!(kept(&log, RemainsKind::Scrap, 7), wrecks[1..]);
        assert_eq!(kept(&log, RemainsKind::Carcass, 8).len(), 1);
        assert_eq!(log.records()[0], sample_record(0), "the gear stays");
        assert_eq!(log.fallen(), &[1, 2, 3, 4, 9].into());
    }

    #[test]
    // However long the game runs the bodies stay bounded, each class alone:
    // the machines' endless waves never push out a carcass.
    fn the_zone_keeps_at_most_its_cap_of_each_class_of_body() {
        let mut log = RemainsLog::default();
        for slot in 0..(CARCASS_CAP as u16 + 5) {
            log.lay(mutt(slot, slot));
        }
        for anomaly in 0..(SCRAP_CAP as u16 + 5) {
            log.lay(stag(anomaly));
        }
        let count = |kind| log.records().iter().filter(|r| r.kind == kind).count();
        assert_eq!(count(RemainsKind::Carcass), CARCASS_CAP);
        assert_eq!(count(RemainsKind::Scrap), SCRAP_CAP);
        assert_eq!(log.records()[0].anomaly, 5, "the five oldest sank out");
        assert_eq!(log.fallen().len(), CARCASS_CAP + 5);
    }

    #[test]
    // A retry keeps what the newest save holds and adds what only the fatal
    // try made, renumbered past the save's ids; merging again adds nothing.
    fn a_retry_merges_without_duplicates_however_often() {
        let mut newest = RemainsLog::default();
        newest.insert(sample_record(0));
        newest.insert(sample_record(1));
        let mut live = newest.clone();
        live.lay(mutt(3, 7));
        // The live log restarted from an older save: its id 1 is new remains.
        let mut moved = sample_record(1);
        moved.at = Vec2::new(5.0, 5.0);
        live = RemainsLog {
            records: vec![sample_record(0), moved.clone(), live.records()[2].clone()],
            fallen: live.fallen.clone(),
        };
        let merged = RemainsLog::merged(&newest, &live);
        let ids: Vec<u64> = merged.records().iter().map(|r| r.id).collect();
        assert_eq!(ids, [0, 1, 2, 3]);
        assert_eq!(merged.records()[1], sample_record(1));
        assert_eq!(merged.records()[2], RemainsRecord { id: 2, ..moved });
        assert_eq!(CreatureBody::of(&merged.records()[3]), Some(mutt(3, 7)));
        assert!(merged.fallen().contains(&3));
        assert_eq!(RemainsLog::merged(&merged, &live), merged);
        assert_eq!(RemainsLog::merged(&merged, &merged), merged);
        assert_eq!(RemainsLog::merged(&newest, &RemainsLog::default()), newest);
    }

    fn deadly(kind: AnomalyKind) -> Cause {
        Cause::Anomaly { kind, index: 12 }
    }

    #[test]
    fn each_anomaly_leaves_its_own_remains_or_none() {
        use AnomalyKind::*;
        let table = [
            (MosquitoBald, Some(RemainsKind::Silhouette)),
            (MeatGrinder, Some(RemainsKind::Candle)),
            (WitchsJelly, Some(RemainsKind::Boot)),
            (MerryGhost, Some(RemainsKind::Body)),
            (Lightning, Some(RemainsKind::Scorch)),
            (HeatPatch, Some(RemainsKind::Ash)),
            (CrawlingShimmer, None),
            (SilverCobweb, None),
            (BurningFluff, None),
            (Shadow, None),
        ];
        for kind in AnomalyKind::ALL {
            let rows = table.iter().filter(|(row, _)| *row == kind).count();
            assert_eq!(rows, 1, "{kind:?} is in the table once");
        }
        for (kind, expected) in table {
            assert_eq!(anomaly_remains(kind), expected, "{kind:?}");
        }
    }

    #[test]
    fn arthur_leaves_his_killers_remains_and_red_gear_alone() {
        for kind in AnomalyKind::ALL {
            let expected = anomaly_remains(kind);
            assert_eq!(
                remains_of(Who::Arthur, deadly(kind)),
                expected.map(|kind| (kind, Victim::Arthur)),
                "{kind:?}"
            );
            assert_eq!(
                remains_of(Who::Stalker, deadly(kind)),
                expected.map(|_| (RemainsKind::Gear, Victim::Red)),
                "{kind:?}"
            );
        }
    }

    #[test]
    fn deaths_no_anomaly_caused_and_the_other_characters_leave_nothing() {
        let anomaly_free = [
            Cause::HeartFailure { index: 3 },
            Cause::Mutant,
            Cause::Gun,
            Cause::Other,
        ];
        for cause in anomaly_free {
            for who in [Who::Stalker, Who::Arthur, Who::Kirill, Who::Tender] {
                assert_eq!(remains_of(who, cause), None, "{who:?} {cause:?}");
            }
        }
        for who in [Who::Kirill, Who::Tender] {
            for kind in AnomalyKind::ALL {
                assert_eq!(remains_of(who, deadly(kind)), None, "{who:?} {kind:?}");
            }
        }
    }

    #[test]
    // The cause names the killer's row; `anomaly_index` is the game's own
    // books, and a death without one must not fall back to row 0.
    fn a_record_takes_its_anomaly_row_from_the_cause() {
        let mut death = outcome(Who::Arthur, AnomalyKind::MeatGrinder, Vec3::ZERO, 0.0);
        death.cause = Cause::Anomaly {
            kind: AnomalyKind::MeatGrinder,
            index: 31,
        };
        for books in [None, Some(5), Some(31)] {
            death.anomaly_index = books;
            let record = death_record(&death, 0).expect("a record");
            assert_eq!(record.anomaly, 31, "books {books:?}");
        }
    }

    fn outcome(who: Who, kind: AnomalyKind, at: Vec3, yaw: f32) -> DeathOutcome {
        DeathOutcome {
            who,
            cause: deadly(kind),
            at,
            anomaly_index: Some(12),
            position: at + Vec3::new(0.5, 0.3, -0.25),
            yaw,
            pose: crate::player::DeathMotion::Slump,
        }
    }

    fn death_app() -> App {
        let mut app = App::new();
        app.add_message::<DeathOutcome>()
            .init_resource::<RemainsLog>()
            .add_systems(Update, record_deaths);
        app
    }

    fn write(app: &mut App, outcome: DeathOutcome) {
        app.world_mut().write_message(outcome);
        app.update();
    }

    #[test]
    fn a_death_lays_one_record_where_the_body_came_to_rest() {
        let mut app = death_app();
        let wrung = outcome(
            Who::Arthur,
            AnomalyKind::MeatGrinder,
            Vec3::new(-40.0, 5.0, 90.0),
            1.25,
        );
        write(&mut app, wrung);
        app.update();
        app.update();
        let log = app.world().resource::<RemainsLog>();
        assert_eq!(
            log.records(),
            [RemainsRecord {
                id: 0,
                kind: RemainsKind::Candle,
                anomaly: 12,
                of: Victim::Arthur,
                at: Vec2::new(-39.5, 89.75),
                yaw: 1.25,
                shape: Vec::new(),
            }]
        );
    }

    #[test]
    fn two_deaths_lay_two_records_under_fresh_ids_within_the_cap() {
        let mut app = death_app();
        let at = Vec3::new(1.0, 0.0, 2.0);
        write(
            &mut app,
            outcome(Who::Stalker, AnomalyKind::Lightning, at, 0.0),
        );
        write(
            &mut app,
            outcome(Who::Arthur, AnomalyKind::HeatPatch, at, 0.0),
        );
        let log = app.world().resource::<RemainsLog>();
        let kinds: Vec<_> = log.records().iter().map(|r| (r.id, r.kind)).collect();
        assert_eq!(kinds, [(0, RemainsKind::Gear), (1, RemainsKind::Ash)]);
        for _ in 0..REMAINS_CAP + 5 {
            write(
                &mut app,
                outcome(Who::Stalker, AnomalyKind::Lightning, at, 0.0),
            );
        }
        let log = app.world().resource::<RemainsLog>();
        assert_eq!(log.records().len(), REMAINS_CAP);
        assert_eq!(log.next_id(), REMAINS_CAP as u64 + 7);
        assert_eq!(log.records()[0].id, 7, "the oldest went first");
    }

    #[test]
    // A maiming hands no outcome on, so it leaves none: that arm is run
    // against the jelly itself (`zone::anomalies`' tests).
    fn a_death_that_leaves_nothing_writes_no_record() {
        let mut app = death_app();
        let mut slump = outcome(Who::Stalker, AnomalyKind::Lightning, Vec3::ZERO, 0.0);
        slump.cause = Cause::Gun;
        write(&mut app, slump);
        assert!(app.world().resource::<RemainsLog>().records().is_empty());
        // The system is live: the next death, by an anomaly, lays one.
        let at = Vec3::new(3.0, 0.0, 4.0);
        write(
            &mut app,
            outcome(Who::Stalker, AnomalyKind::Lightning, at, 0.0),
        );
        assert_eq!(app.world().resource::<RemainsLog>().records().len(), 1);
    }

    #[test]
    // The splash's retry merges the live log into the newest save's, and a
    // second retry merges again: the death stays once.
    fn a_retry_keeps_the_death_once() {
        let mut app = death_app();
        let at = Vec3::new(7.0, 1.0, 8.0);
        write(
            &mut app,
            outcome(Who::Arthur, AnomalyKind::MosquitoBald, at, 0.5),
        );
        let live = app.world().resource::<RemainsLog>().clone();
        let newest = RemainsLog::default();
        let retried = RemainsLog::merged(&newest, &live);
        assert_eq!(retried.records().len(), 1);
        assert_eq!(retried.records()[0].kind, RemainsKind::Silhouette);
        assert_eq!(RemainsLog::merged(&retried, &live), retried);
        assert_eq!(RemainsLog::merged(&retried, &retried), retried);
    }

    #[test]
    fn replaying_the_sacrifice_keeps_the_first_arthur_candle_at_each_grinder() {
        let mut app = death_app();
        let first = outcome(
            Who::Arthur,
            AnomalyKind::MeatGrinder,
            Vec3::new(7.0, 1.0, 8.0),
            0.5,
        );
        write(&mut app, first);
        let live = app.world().resource::<RemainsLog>().clone();
        let retried = RemainsLog::merged(&RemainsLog::default(), &live);
        app.insert_resource(retried);

        let replay = outcome(
            Who::Arthur,
            AnomalyKind::MeatGrinder,
            Vec3::new(8.0, 1.0, 9.0),
            1.0,
        );
        write(&mut app, replay);
        let log = app.world().resource::<RemainsLog>();
        assert_eq!(log.records(), live.records());

        let mut separate_try = death_app();
        write(&mut separate_try, replay);
        let separate_log = separate_try.world().resource::<RemainsLog>();
        assert_eq!(RemainsLog::merged(log, separate_log), live);

        write(
            &mut app,
            DeathOutcome {
                cause: Cause::Anomaly {
                    kind: AnomalyKind::MeatGrinder,
                    index: 13,
                },
                ..replay
            },
        );
        let log = app.world().resource::<RemainsLog>();
        assert_eq!(log.records().len(), 2);
        assert_eq!(log.records()[1].anomaly, 13);
    }

    #[test]
    fn an_empty_log_starts_at_zero() {
        assert_eq!(RemainsLog::default().next_id(), 0);
    }

    #[test]
    fn every_word_reads_back() {
        for kind in RemainsKind::ALL {
            assert_eq!(RemainsKind::from_word(kind.word()), Some(kind));
        }
        let creatures = CreatureKind::ALL.map(Victim::Creature);
        for victim in Victim::NAMED.into_iter().chain(creatures) {
            assert_eq!(Victim::from_word(victim.word()), Some(victim));
        }
        assert_eq!(RemainsKind::from_word("Gear"), None);
        assert_eq!(Victim::from_word("stalker"), None);
    }
}
