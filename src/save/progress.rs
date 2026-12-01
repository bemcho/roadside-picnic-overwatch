//! The save's text format: one `key values` line per field.

use std::collections::BTreeSet;
use std::fmt::Write;

use bevy::prelude::*;

#[cfg(test)]
use crate::world::Explored;
use crate::zone::RemainsLog;
use crate::zone::collect::{Claimed, Hoard};
use crate::zone::remains::{RemainsKind, RemainsRecord, Victim};

const HEADER: &str = "roadside-picnic progress 2";
/// Saves before the slots: no time saved, and `chapter1 done` was the only
/// record of a finished chapter.
const HEADER_V1: &str = "roadside-picnic progress 1";
/// The key of a victim-remains line, one per group, written after `found`.
const REMAINS: &str = "remains";
/// The key of a collectibles line, `claimed <hoard> <id>...`, one per hoard,
/// written after the remains.
const CLAIMED: &str = "claimed";

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Progress {
    pub hours: f32,
    pub stalker: Vec3,
    pub car: Vec3,
    pub car_yaw: f32,
    /// Where the stalker left the carrier (x, z) and its yaw; none while it
    /// keeps to the Institute's schedule.
    pub carrier: Option<(Vec2, f32)>,
    /// The anomalies found by nuts, by index; none until one is.
    pub found: Vec<u16>,
    /// Chapter 1 stands finished now (a replay under way does not).
    pub chapter_one: bool,
    /// Chapter 4 stands finished now (`chapter4 done`; a save under way,
    /// or one from before Chapter 4, has no such line).
    pub chapter_four: bool,
    /// Every chapter ever finished, which a replay never clears: it lists
    /// the chapters to replay.
    pub finished: BTreeSet<u8>,
    /// When it was saved, in seconds since 1970 (0 for a v1 save, which the
    /// slot list dates by its file instead).
    pub saved_at: u64,
    pub surveyed: Vec<bool>,
    /// The victim groups the Zone keeps (`remains` lines); none in a save
    /// from before them.
    pub remains: RemainsLog,
    /// The collectibles taken (`claimed` lines); none in a save from before
    /// them.
    pub claimed: Claimed,
}

impl Progress {
    pub fn to_text(&self) -> String {
        let surveyed: String = self
            .surveyed
            .iter()
            .map(|&seen| if seen { '1' } else { '0' })
            .collect();
        let [x, y, z] = self.stalker.to_array();
        let [cx, cy, cz] = self.car.to_array();
        let carrier = self
            .carrier
            .map(|(at, yaw)| format!("carrier {} {} {yaw}\n", at.x, at.y))
            .unwrap_or_default();
        let found = if self.found.is_empty() {
            String::new()
        } else {
            let indices: Vec<String> = self.found.iter().map(u16::to_string).collect();
            format!("found {}\n", indices.join(" "))
        };
        let remains: String = self.remains.records().iter().map(remains_line).collect();
        let claimed: String = Hoard::ALL
            .into_iter()
            .filter_map(|hoard| claimed_line(&self.claimed, hoard))
            .collect();
        let chapter = if self.chapter_one {
            "chapter1 done\n"
        } else {
            ""
        };
        let chapter_four = if self.chapter_four {
            "chapter4 done\n"
        } else {
            ""
        };
        let finished = if self.finished.is_empty() {
            String::new()
        } else {
            let chapters: Vec<String> = self.finished.iter().map(u8::to_string).collect();
            format!("finished {}\n", chapters.join(" "))
        };
        format!(
            "{HEADER}\nsaved {}\nhours {}\nstalker {x} {y} {z}\ncar {cx} {cy} {cz} {}\n{carrier}{found}{remains}{claimed}{chapter}{chapter_four}{finished}surveyed {surveyed}\n",
            self.saved_at, self.hours, self.car_yaw
        )
    }

    pub fn from_text(text: &str) -> Option<Self> {
        // Remains and claimed lines are read wherever they stand, and a
        // damaged one is dropped alone: losing a group of remains or of
        // claims must not lose the save.
        let (remains, lines): (Vec<&str>, Vec<&str>) = text
            .lines()
            .partition(|line| line.split(' ').next() == Some(REMAINS));
        let (claimed, lines): (Vec<&str>, Vec<&str>) = lines
            .into_iter()
            .partition(|line| line.split(' ').next() == Some(CLAIMED));
        let mut lines = lines.into_iter().peekable();
        let v1 = match lines.next()? {
            HEADER => false,
            HEADER_V1 => true,
            _ => return None,
        };
        let mut field = |key: &str, optional: bool| {
            let (name, value) = lines.peek()?.split_once(' ')?;
            if name != key {
                // A missing optional line leaves the next for its own field.
                return (!optional).then_some(None)?;
            }
            lines.next();
            Some(Some(value))
        };
        let saved_at = if v1 {
            0
        } else {
            field("saved", false)??.parse().ok()?
        };
        let [hours] = numbers(field("hours", false)??)?;
        let [x, y, z] = numbers(field("stalker", false)??)?;
        let [cx, cy, cz, car_yaw] = numbers(field("car", false)??)?;
        let carrier = match field("carrier", true).flatten() {
            Some(value) => {
                let [ax, az, yaw] = numbers(value)?;
                Some((Vec2::new(ax, az), yaw))
            }
            None => None,
        };
        let found = match field("found", true).flatten() {
            Some(value) => value
                .split_whitespace()
                .map(|index| index.parse().ok())
                .collect::<Option<_>>()?,
            None => Vec::new(),
        };
        let chapter_one = match field("chapter1", true).flatten() {
            Some(value) => (value == "done").then_some(true)?,
            None => false,
        };
        let chapter_four = match field("chapter4", true).flatten() {
            Some(value) => (value == "done").then_some(true)?,
            None => false,
        };
        let mut finished: BTreeSet<u8> = match field("finished", true).flatten() {
            Some(value) => value
                .split_whitespace()
                .map(|chapter| chapter.parse().ok())
                .collect::<Option<_>>()?,
            None => BTreeSet::new(),
        };
        if chapter_one {
            finished.insert(1);
        }
        if chapter_four {
            finished.insert(4);
        }
        let surveyed = field("surveyed", false)??
            .chars()
            .map(|cell| match cell {
                '0' => Some(false),
                '1' => Some(true),
                _ => None,
            })
            .collect::<Option<_>>()?;
        Some(Self {
            hours,
            stalker: Vec3::new(x, y, z),
            car: Vec3::new(cx, cy, cz),
            car_yaw,
            carrier,
            found,
            chapter_one,
            chapter_four,
            finished,
            saved_at,
            surveyed,
            remains: read_remains(&remains),
            claimed: claimed
                .iter()
                .filter_map(|line| claims(line))
                .flatten()
                .collect(),
        })
    }
}

/// `claimed <hoard> <id>...`, or nothing when none of `hoard` is taken.
fn claimed_line(claimed: &Claimed, hoard: Hoard) -> Option<String> {
    let ids: Vec<String> = claimed.ids(hoard).map(|id| id.to_string()).collect();
    (!ids.is_empty()).then(|| format!("{CLAIMED} {} {}\n", hoard.word(), ids.join(" ")))
}

/// The claims on one `claimed` line; none when any part of it is damaged.
fn claims(line: &str) -> Option<Vec<(Hoard, u16)>> {
    let mut words = line.split_whitespace().skip(1);
    let hoard = Hoard::from_word(words.next()?)?;
    let ids: Vec<(Hoard, u16)> = words
        .map(|id| id.parse().ok().map(|id| (hoard, id)))
        .collect::<Option<_>>()?;
    (!ids.is_empty()).then_some(ids)
}

/// `remains <id> <kind> <anomaly> <of> <x> <z> <yaw> [shape...]`.
fn remains_line(record: &RemainsRecord) -> String {
    let RemainsRecord {
        id,
        kind,
        anomaly,
        of,
        at,
        yaw,
        shape,
    } = record;
    let mut line = format!(
        "{REMAINS} {id} {} {anomaly} {} {} {} {yaw}",
        kind.word(),
        of.word(),
        at.x,
        at.y
    );
    for value in shape {
        let _ = write!(line, " {value}");
    }
    line.push('\n');
    line
}

/// The groups the lines hold; a line that doesn't read is dropped, as is a
/// second group under an id already read.
fn read_remains(lines: &[&str]) -> RemainsLog {
    let mut log = RemainsLog::default();
    for line in lines {
        match remains_record(line) {
            Some(record) => {
                log.insert(record);
            }
            None => warn!("Dropped a damaged line from a save: {line}"),
        }
    }
    log
}

fn remains_record(line: &str) -> Option<RemainsRecord> {
    let mut words = line.split_whitespace().skip(1);
    let id = words.next()?.parse().ok()?;
    let kind = RemainsKind::from_word(words.next()?)?;
    let anomaly = words.next()?.parse().ok()?;
    let of = Victim::from_word(words.next()?)?;
    let values: Vec<f32> = words.map(finite).collect::<Option<_>>()?;
    let [x, z, yaw, shape @ ..] = values.as_slice() else {
        return None;
    };
    Some(RemainsRecord {
        id,
        kind,
        anomaly,
        of,
        at: Vec2::new(*x, *z),
        yaw: *yaw,
        shape: shape.to_vec(),
    })
}

/// `N` finite numbers separated by spaces.
fn numbers<const N: usize>(text: &str) -> Option<[f32; N]> {
    let values: Vec<f32> = text.split_whitespace().map(finite).collect::<Option<_>>()?;
    values.try_into().ok()
}

/// A finite number, or none.
fn finite(text: &str) -> Option<f32> {
    text.parse().ok().filter(|value: &f32| value.is_finite())
}

#[cfg(test)]
/// A save with every optional line present but Chapter 4's.
pub(crate) fn sample() -> Progress {
    Progress {
        hours: 31.25,
        stalker: Vec3::new(840.5, 2.25, -113.0),
        car: Vec3::new(-12.0, 0.5, 400.125),
        car_yaw: -1.5,
        carrier: Some((Vec2::new(-356.0, -588.5), 4.75)),
        found: vec![3, 9, 12],
        chapter_one: true,
        chapter_four: false,
        finished: [1].into(),
        saved_at: 1_764_500_000,
        surveyed: Explored::default().cells().map(|_| false).collect(),
        remains: sample_remains(),
        claimed: [(Hoard::Artifact, 2), (Hoard::Artifact, 17)]
            .into_iter()
            .collect(),
    }
}

#[cfg(test)]
/// Red's gear, and Arthur's candle with a pose to rebuild.
fn sample_remains() -> RemainsLog {
    use crate::zone::remains::sample_record;

    let mut log = RemainsLog::default();
    log.insert(RemainsRecord {
        anomaly: 7,
        ..sample_record(4)
    });
    log.insert(RemainsRecord {
        id: 11,
        kind: RemainsKind::Candle,
        anomaly: 41,
        of: Victim::Arthur,
        at: Vec2::new(12.0, -300.75),
        yaw: -0.25,
        shape: vec![0.5, 2.0, 1.0],
    });
    log
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::zone::collect::Collectible;

    fn progress() -> Progress {
        sample()
    }

    fn remains_ids(progress: &Progress) -> Vec<u64> {
        progress.remains.records().iter().map(|r| r.id).collect()
    }

    #[test]
    fn progress_reads_back_as_written() {
        let mut saved = progress();
        saved.surveyed[7] = true;
        saved.surveyed[1000] = true;
        assert_eq!(Progress::from_text(&saved.to_text()), Some(saved.clone()));
        // The carrier's line is there only once the stalker has taken it.
        saved.carrier = None;
        assert!(!saved.to_text().contains("carrier"));
        assert_eq!(Progress::from_text(&saved.to_text()), Some(saved.clone()));
        // So are the found anomalies' and the finished chapter's.
        saved.found.clear();
        saved.chapter_one = false;
        let text = saved.to_text();
        assert!(!text.contains("found") && !text.contains("chapter1"));
        assert_eq!(Progress::from_text(&text), Some(saved));
    }

    #[test]
    fn a_damaged_or_foreign_save_is_ignored() {
        let text = progress().to_text();
        assert!(Progress::from_text(&text.replace("progress 2", "progress 9")).is_none());
        assert!(Progress::from_text(&text.replace("saved 1764500000", "saved soon")).is_none());
        assert!(Progress::from_text(&text.replace("hours 31.25", "hours lots")).is_none());
        assert!(Progress::from_text(&text.replace("hours 31.25", "hours NaN")).is_none());
        assert!(Progress::from_text(&text.replace("surveyed 0", "surveyed x")).is_none());
        let cut = &text[..text.len() / 2];
        let restored = Progress::from_text(cut).map(|progress| progress.surveyed);
        assert!(restored.is_none_or(|cells| Explored::from_cells(cells).is_none()));
    }

    /// A v2 save from before remains, as the game wrote it.
    const V2_WITHOUT_REMAINS: &str = "roadside-picnic progress 2\nsaved 1764500000\nhours 31.25\nstalker 840.5 2.25 -113\ncar -12 0.5 400.125 -1.5\ncarrier -356 -588.5 4.75\nfound 3 9 12\nchapter1 done\nfinished 1\nsurveyed 0110\n";

    #[test]
    fn a_save_without_remains_reads_and_writes_back_unchanged() {
        let read = Progress::from_text(V2_WITHOUT_REMAINS).expect("a v2 save reads");
        assert!(read.remains.records().is_empty());
        assert_eq!(read.found, vec![3, 9, 12]);
        assert_eq!(read.to_text(), V2_WITHOUT_REMAINS, "byte for byte");
        let v1 = "roadside-picnic progress 1\nhours 9\nstalker 1 2 3\ncar 4 5 6 0.5\nsurveyed 01\n";
        let read = Progress::from_text(v1).expect("a v1 save reads");
        assert!(read.remains.records().is_empty());
        assert!(!read.to_text().contains("remains"));
    }

    #[test]
    fn remains_are_written_after_the_found_anomalies_oldest_first() {
        let saved = Progress {
            claimed: Claimed::default(),
            ..progress()
        };
        let text = saved.to_text();
        assert!(
            text.contains(
                "\nfound 3 9 12\nremains 4 gear 7 red -120.5 64.25 1.5\nremains 11 candle 41 arthur 12 -300.75 -0.25 0.5 2 1\nchapter1 done\n"
            ),
            "{text}"
        );
        assert_eq!(Progress::from_text(&text), Some(saved));
    }

    #[test]
    fn a_bad_remains_line_is_dropped_and_the_save_still_reads() {
        let good = progress().to_text();
        let kept = |text: &str| Progress::from_text(text).map(|read| remains_ids(&read));
        for bad in [
            "remains",
            "remains 5",
            "remains 5 puddle 7 red 1 2 3",
            "remains 5 gear 7 stalker 1 2 3",
            "remains 5 gear -7 red 1 2 3",
            "remains five gear 7 red 1 2 3",
            "remains 5 gear 7 red 1 2",
            "remains 5 gear 7 red 1 x 3",
            "remains 5 gear 7 red 1 2 NaN",
            "remains 5 gear 7 red 1 2 3 0.5 inf",
            "remains 5 gear 7 red 1 2 3 0.5 bent",
        ] {
            let text = good.replace("remains 11 ", &format!("{bad}\nremains 11 "));
            assert_eq!(kept(&text), Some(vec![4, 11]), "{bad}");
        }
        // A second group under a kept id is the same group again.
        let twice = good.replace("chapter1", "remains 11 gear 7 red 1 2 3\nchapter1");
        assert_eq!(Progress::from_text(&twice), Some(progress()));
        // Out of place, a good line still counts.
        let moved = good.replace("remains 4 gear 7 red -120.5 64.25 1.5\n", "");
        let moved = moved.replace(
            "surveyed",
            "remains 4 gear 7 red -120.5 64.25 1.5\nsurveyed",
        );
        assert_eq!(kept(&moved), Some(vec![4, 11]));
        assert_eq!(Progress::from_text(&moved), Some(progress()));
    }

    #[test]
    // A stash taken keeps its own line and id, apart from the artifact of the
    // same id: loading it back (a restore, a replay, a retry) hides only it.
    fn a_claimed_stash_is_saved_on_its_own_line() {
        let mut saved = progress();
        saved.claimed.claim(Collectible {
            hoard: Hoard::Stash,
            id: 2,
        });
        let text = saved.to_text();
        assert!(
            text.contains("claimed artifact 2 17\nclaimed stash 2\n"),
            "{text}"
        );
        let read = Progress::from_text(&text).expect("the save reads");
        assert_eq!(read.claimed.ids(Hoard::Stash).collect::<Vec<_>>(), [2]);
        assert_eq!(read, saved);
    }

    #[test]
    // One line per hoard, after the remains; read wherever it stands.
    fn the_claimed_artifacts_are_written_after_the_remains() {
        let saved = progress();
        let text = saved.to_text();
        assert!(
            text.contains("0.5 2 1\nclaimed artifact 2 17\nchapter1 done\n"),
            "{text}"
        );
        assert_eq!(Progress::from_text(&text), Some(saved.clone()));
        let moved = text
            .replace("claimed artifact 2 17\n", "")
            .replace("surveyed", "claimed artifact 2 17\nsurveyed");
        assert_eq!(Progress::from_text(&moved), Some(saved));
        let read = Progress::from_text(V2_WITHOUT_REMAINS).expect("a v2 save reads");
        assert_eq!(
            read.claimed,
            Claimed::default(),
            "an older save claims nothing"
        );
    }

    #[test]
    fn a_bad_claimed_line_is_dropped_and_the_save_still_reads() {
        let good = progress().to_text();
        for bad in [
            "claimed",
            "claimed artifact",
            "claimed cache 4",
            "claimed artifact 4 x",
            "claimed artifact -4",
            "claimed artifact 70000",
        ] {
            let text = good.replace("chapter1", &format!("{bad}\nchapter1"));
            let read = Progress::from_text(&text).expect("the save still reads");
            assert_eq!(read.claimed, progress().claimed, "{bad} dropped alone");
        }
    }

    #[test]
    fn a_save_reads_its_youngest_remains_up_to_the_cap() {
        let mut text = progress().to_text();
        let lines: String = (100..130)
            .rev()
            .map(|id| format!("remains {id} ash 3 arthur 1 2 0\n"))
            .collect();
        text = text.replace("chapter1", &format!("{lines}chapter1"));
        let read = Progress::from_text(&text).expect("the save reads");
        assert_eq!(remains_ids(&read), (106..130).collect::<Vec<_>>());
    }

    #[test]
    fn a_v2_save_reads_back_as_written() {
        let mut saved = progress();
        saved.finished = [1].into();
        saved.saved_at = 1_764_500_000;
        let text = saved.to_text();
        assert!(text.starts_with("roadside-picnic progress 2\nsaved 1764500000\n"));
        assert!(text.contains("\nfinished 1\n"));
        assert_eq!(Progress::from_text(&text), Some(saved.clone()));
        // A chapter standing finished is always among those ever finished.
        saved.finished.clear();
        saved.chapter_one = false;
        assert!(!saved.to_text().contains("finished"));
        assert_eq!(Progress::from_text(&saved.to_text()), Some(saved));
    }

    #[test]
    fn chapter_four_done_round_trips_and_v2_files_read() {
        let mut saved = progress();
        saved.chapter_four = true;
        saved.finished = [1, 4].into();
        let text = saved.to_text();
        assert!(text.contains("\nchapter1 done\nchapter4 done\nfinished 1 4\n"));
        assert_eq!(Progress::from_text(&text), Some(saved.clone()));
        // A v2 file from before Chapter 4 has no such line: not done.
        let v2 = text.replace("chapter4 done\n", "");
        let read = Progress::from_text(&v2).expect("a v2 save reads");
        assert!(!read.chapter_four);
        // A chapter standing finished is always among those ever finished.
        let unlisted = text.replace("finished 1 4\n", "");
        let read = Progress::from_text(&unlisted).map(|read| read.finished);
        assert_eq!(read, Some([1, 4].into()));
    }

    #[test]
    fn a_v1_save_still_reads() {
        let v1 = "roadside-picnic progress 1\nhours 9\nstalker 1 2 3\ncar 4 5 6 0.5\nchapter1 done\nsurveyed 0101\n";
        let read = Progress::from_text(v1).expect("a v1 save reads");
        assert_eq!(read.saved_at, 0);
        assert!(read.chapter_one);
        assert_eq!(read.finished, [1].into());
        let unfinished = v1.replace("chapter1 done\n", "");
        let read = Progress::from_text(&unfinished).expect("a v1 save reads");
        assert!(read.finished.is_empty());
    }
}
