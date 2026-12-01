//! What the Zone leaves of its victims: one record per victim-remains
//! group, kept in the save (`save/progress.rs`, the `remains` lines) so a
//! death stays visible after a retry or a reload. Seeded remains, the
//! earlier stalkers' leftovers at each anomaly, come from the placement
//! table and are never saved.

use bevy::prelude::*;

/// At most this many victim groups are kept; the oldest goes first.
pub(crate) const REMAINS_CAP: usize = 24;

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

/// The victim groups the Zone keeps, oldest first, never more than
/// [`REMAINS_CAP`].
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub(crate) struct RemainsLog {
    records: Vec<RemainsRecord>,
}

impl RemainsLog {
    /// The groups kept, oldest first.
    pub fn records(&self) -> &[RemainsRecord] {
        &self.records
    }

    /// The id the next group made takes: younger than any kept.
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "outcome capture (remains plan, Task 2) names new groups"
        )
    )]
    pub fn next_id(&self) -> u64 {
        self.records
            .last()
            .map_or(0, |youngest| youngest.id.saturating_add(1))
    }

    /// Keeps `record` unless its id is already kept, then drops the oldest
    /// groups beyond the cap. Whatever the order records come in, the
    /// youngest [`REMAINS_CAP`] are kept, so a group once evicted never
    /// comes back from an older copy of the log. Returns whether it is kept.
    pub fn insert(&mut self, record: RemainsRecord) -> bool {
        let id = record.id;
        let Err(at) = self.records.binary_search_by_key(&id, |kept| kept.id) else {
            return false;
        };
        self.records.insert(at, record);
        let excess = self.records.len().saturating_sub(REMAINS_CAP);
        self.records.drain(..excess);
        self.records.first().is_some_and(|oldest| oldest.id <= id)
    }
}

impl RemainsKind {
    pub const ALL: [Self; 8] = [
        Self::Silhouette,
        Self::Candle,
        Self::Boot,
        Self::Body,
        Self::Scorch,
        Self::Ash,
        Self::Gear,
        Self::Wreck,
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
        }
    }

    pub fn from_word(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.word() == word)
    }
}

impl Victim {
    pub const ALL: [Self; 6] = [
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
        }
    }

    pub fn from_word(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|victim| victim.word() == word)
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

    #[test]
    fn an_empty_log_starts_at_zero() {
        assert_eq!(RemainsLog::default().next_id(), 0);
    }

    #[test]
    fn every_word_reads_back() {
        for kind in RemainsKind::ALL {
            assert_eq!(RemainsKind::from_word(kind.word()), Some(kind));
        }
        for victim in Victim::ALL {
            assert_eq!(Victim::from_word(victim.word()), Some(victim));
        }
        assert_eq!(RemainsKind::from_word("Gear"), None);
        assert_eq!(Victim::from_word("stalker"), None);
    }
}
