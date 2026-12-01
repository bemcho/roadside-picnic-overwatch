//! The save's text format: one `key values` line per field.

use std::collections::BTreeSet;

use bevy::prelude::*;

#[cfg(test)]
use crate::world::Explored;

const HEADER: &str = "roadside-picnic progress 2";
/// Saves before the slots: no time saved, and `chapter1 done` was the only
/// record of a finished chapter.
const HEADER_V1: &str = "roadside-picnic progress 1";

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
            "{HEADER}\nsaved {}\nhours {}\nstalker {x} {y} {z}\ncar {cx} {cy} {cz} {}\n{carrier}{found}{chapter}{chapter_four}{finished}surveyed {surveyed}\n",
            self.saved_at, self.hours, self.car_yaw
        )
    }

    pub fn from_text(text: &str) -> Option<Self> {
        let mut lines = text.lines().peekable();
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
        })
    }
}

/// `N` finite numbers separated by spaces.
fn numbers<const N: usize>(text: &str) -> Option<[f32; N]> {
    let values: Vec<f32> = text
        .split_whitespace()
        .map(|value| value.parse().ok().filter(|value: &f32| value.is_finite()))
        .collect::<Option<_>>()?;
    values.try_into().ok()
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
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn progress() -> Progress {
        sample()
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
