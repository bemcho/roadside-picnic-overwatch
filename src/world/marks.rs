//! The player's own marks on the M map: a pin where they right-clicked and a
//! short note of their own. They are the player's, not the map's knowledge:
//! a pin may sit on unsurveyed ground and reveals nothing. They are saved with
//! the progress (`mark <x> <z> <note>`, see `save/progress.rs`).

use bevy::prelude::*;

/// How many marks the map holds.
pub const MARK_CAP: usize = 64;
/// The longest note, in characters.
pub const NOTE_CHARS: usize = 40;

/// One pin: where, in the world's metres (x, z), and what the player wrote.
#[derive(Clone, Debug, PartialEq)]
pub struct MapMark {
    pub at: Vec2,
    pub note: String,
}

#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct MapMarks(Vec<MapMark>);

/// A note as it is kept: no control characters, trimmed, at most
/// [`NOTE_CHARS`] long.
pub fn clean_note(note: &str) -> String {
    let kept: String = note.chars().filter(|c| !c.is_control()).collect();
    kept.trim().chars().take(NOTE_CHARS).collect()
}

impl MapMarks {
    pub fn marks(&self) -> &[MapMark] {
        &self.0
    }

    pub fn is_full(&self) -> bool {
        self.0.len() >= MARK_CAP
    }

    /// Adds a pin; none past the cap.
    pub fn place(&mut self, at: Vec2, note: &str) -> bool {
        if self.is_full() || !at.is_finite() {
            return false;
        }
        self.0.push(MapMark {
            at,
            note: clean_note(note),
        });
        true
    }

    pub fn remove(&mut self, index: usize) {
        if index < self.0.len() {
            self.0.remove(index);
        }
    }

    pub fn move_to(&mut self, index: usize, at: Vec2) {
        if let Some(mark) = self.0.get_mut(index)
            && at.is_finite()
        {
            mark.at = at;
        }
    }

    /// The pin nearest `at` within `reach` metres.
    pub fn nearest(&self, at: Vec2, reach: f32) -> Option<usize> {
        self.0
            .iter()
            .enumerate()
            .map(|(index, mark)| (index, mark.at.distance(at)))
            .filter(|&(_, distance)| distance <= reach)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(index, _)| index)
    }

    /// The marks as the save keeps them, a line each.
    pub fn to_lines(&self) -> String {
        let mut lines = String::new();
        for mark in &self.0 {
            lines.push_str(&format!(
                "mark {} {} {}\n",
                mark.at.x,
                mark.at.y,
                escape(&mark.note)
            ));
        }
        lines
    }

    /// Reads the `mark` lines back; a damaged one is dropped, the rest kept up
    /// to the cap.
    pub fn from_lines(lines: &[&str]) -> Self {
        let mut marks = Self::default();
        for line in lines {
            let mut words = line.splitn(4, ' ');
            let (Some("mark"), Some(x), Some(z)) = (words.next(), words.next(), words.next())
            else {
                continue;
            };
            let (Ok(x), Ok(z)) = (x.parse::<f32>(), z.parse::<f32>()) else {
                continue;
            };
            marks.place(Vec2::new(x, z), &unescape(words.next().unwrap_or_default()));
        }
        marks
    }
}

/// A note on one line with no surprise for the format: a backslash, a newline
/// and a carriage return are written as `\\`, `\n` and `\r`.
fn escape(note: &str) -> String {
    let mut out = String::with_capacity(note.len());
    for c in note.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            c => out.push(c),
        }
    }
    out
}

fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_round_trip_through_their_lines_with_odd_notes() {
        let mut marks = MapMarks::default();
        marks.place(Vec2::new(-512.5, 80.25), "camp by the \\ well");
        marks.place(Vec2::new(30.0, -7.0), "");
        marks.place(Vec2::new(1.0, 2.0), "  two  spaces ");
        let text = marks.to_lines();
        assert_eq!(text.lines().count(), 3, "one line each: {text:?}");
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(MapMarks::from_lines(&lines), marks);
    }

    #[test]
    fn a_newline_or_a_space_cannot_break_the_format() {
        // Control characters never get into a note; a backslash that would
        // read as an escape is itself escaped.
        assert_eq!(clean_note("a\nb\r\tc"), "abc");
        let mut marks = MapMarks::default();
        marks.place(Vec2::ZERO, "x\\ny");
        let line = marks.to_lines();
        assert_eq!(line.lines().count(), 1);
        assert_eq!(unescape(escape("a\nb\r\\c").as_str()), "a\nb\r\\c");
        let lines: Vec<&str> = line.lines().collect();
        assert_eq!(MapMarks::from_lines(&lines).marks()[0].note, "x\\ny");
    }

    #[test]
    fn notes_are_cut_and_marks_capped() {
        let mut marks = MapMarks::default();
        marks.place(Vec2::ZERO, &"n".repeat(100));
        assert_eq!(marks.marks()[0].note.chars().count(), NOTE_CHARS);
        for i in 1..MARK_CAP + 10 {
            let placed = marks.place(Vec2::splat(i as f32), "p");
            assert_eq!(placed, i < MARK_CAP, "pin {i}");
        }
        assert_eq!(marks.marks().len(), MARK_CAP);
        // A save with too many reads up to the cap.
        let text = format!("{}mark 1 1 extra\n", marks.to_lines());
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(MapMarks::from_lines(&lines).marks().len(), MARK_CAP);
    }

    #[test]
    fn damaged_mark_lines_are_dropped_alone() {
        let lines = [
            "mark 1 2 fine",
            "mark x 2 bad",
            "mark 5",
            "mark nan 1 no",
            "mark 3 4",
        ];
        let marks = MapMarks::from_lines(&lines);
        assert_eq!(marks.marks().len(), 2, "only the two sound lines");
        assert_eq!(marks.marks()[0].note, "fine");
    }

    #[test]
    fn pins_are_found_moved_and_removed() {
        let mut marks = MapMarks::default();
        marks.place(Vec2::new(0.0, 0.0), "a");
        marks.place(Vec2::new(100.0, 0.0), "b");
        assert_eq!(marks.nearest(Vec2::new(90.0, 5.0), 20.0), Some(1));
        assert_eq!(marks.nearest(Vec2::new(50.0, 0.0), 20.0), None);
        marks.move_to(1, Vec2::new(5.0, 5.0));
        assert_eq!(marks.nearest(Vec2::new(6.0, 5.0), 3.0), Some(1));
        marks.remove(0);
        assert_eq!(marks.marks().len(), 1);
        assert_eq!(marks.marks()[0].note, "b");
    }
}
