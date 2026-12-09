//! The save's text format: one `key values` line per field.

use std::collections::BTreeSet;
use std::fmt::Write;

use bevy::prelude::*;
use gt_map::{Pins, Strokes};

use crate::world::{SitesFound, baked_spot, resolve_prop, survey_from_cells};
use crate::zone::carry::{Placed, PlacedProps};
use crate::zone::collect::{Claimed, Collectible, Hoard};
use crate::zone::dropped::Dropped;
use crate::zone::inventory::Inventory;
use crate::zone::locker::Stored;
use crate::zone::remains::{RemainsKind, RemainsRecord, Victim};
use crate::zone::{
    BaldImpact, BaldImpacts, Fleet, HullKind, NutPouch, RemainsLog, WreckLog, WreckRecord,
    kind_from_word, kind_word,
};

const HEADER: &str = "roadside-picnic progress 2";
/// Saves before the slots: no time saved, and `chapter1 done` was the only
/// record of a finished chapter.
const HEADER_V1: &str = "roadside-picnic progress 1";
/// The key of a victim-remains line, one per group, written after `found`.
const REMAINS: &str = "remains";
/// The key of the fallen mutants' line, `fallen <slot>...`, written after
/// the remains: the spawn slots of the mutants the anomalies took for good.
const FALLEN: &str = "fallen";
const BALD_IMPACT: &str = "bald_impact";
const NUTS: &str = "nuts";
/// The key of a collectibles line, `claimed <hoard> <id>...`, one per hoard,
/// written after the remains.
const CLAIMED: &str = "claimed";
/// The key of the carried things' line, `carried <hoard> <id>...` in the order
/// taken, written after the claimed lines (`claimed` stays the record of what
/// was taken; these are the ones still in the stalker's hands). A prop adds
/// its row's baked spot, `prop <row> <x0> <z0>`, so a rebake that renumbers
/// the dressing finds it again (`world::resolve_prop`).
const CARRIED: &str = "carried";
const STASHED: &str = "stashed";
/// The key of a placed prop's line, `placed <row> <x0> <z0> <x> <z> <yaw>`,
/// one per prop the stalker put down (`zone::carry::PlacedProps`, oldest
/// first), written after the carried line; `x0 z0` is the row's baked spot,
/// as on the carried line. The older `placed <row> <x> <z> <yaw>` reads by id.
const PLACED: &str = "placed";
/// The key of a dropped thing's line, `dropped <hoard> <id> <x> <z>`, one per
/// artifact or stash loot the stalker let go of (`zone::dropped::Dropped`,
/// oldest first), written after the placed lines. A prop is never on it: it
/// is placed.
const DROPPED: &str = "dropped";
/// The key of a vehicle wreck's line, one per wreck, written after the remains.
const WRECK: &str = "wreck";
/// The key of a wrecked vehicle's line, one per hull the anomalies have
/// wrecked, written after the wrecks.
const DAMAGE: &str = "damage";
/// The key of a map mark's line, `mark <x> <z> <note>`, one per pin the player
/// put on the M map (`gt_map::Pins`), written after the damage lines. The
/// note is the rest of the line, with `\\`, newline and carriage return escaped.
const MARK: &str = "mark";
/// The key of a pen stroke's line, `stroke <colour> <x> <z> <x> <z>...`, one
/// per stroke the player drew on the M map (`gt_map::Strokes`), written
/// after the marks.
const STROKE: &str = "stroke";
/// The key of the line listing the Zone sites the stalker has come near,
/// `sites <index>...` (`world::SitesFound`), written after the marks. Always
/// written, even empty; a save without it is from before the rule and shows
/// the sites in its surveyed cells.
const SITES: &str = "sites";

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
    /// Chapter 1 came home, but its epilogue had not run to its end when
    /// saved (`chapter1 epilogue`); only with `chapter_one`.
    pub epilogue_owed: bool,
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
    pub bald_impacts: BaldImpacts,
    pub nuts: NutPouch,
    /// The collectibles taken (`claimed` lines); none in a save from before
    /// them.
    pub claimed: Claimed,
    /// What the stalker still carries (the `carried` line); none in a save
    /// from before the inventory.
    pub carried: Inventory,
    /// What the hangar's locker holds (the `stashed` line); empty in a save
    /// from before it.
    pub stashed: Stored,
    /// The props put down as markers (`placed` lines); none in a save from
    /// before them.
    pub placed: PlacedProps,
    /// The artifacts and stash loot lying where they were dropped (`dropped`
    /// lines); none in a save from before them.
    pub dropped: Dropped,
    /// The vehicle wrecks the Zone keeps (`wreck` lines).
    pub wrecks: WreckLog,
    /// Which of the stalker's vehicles are wrecked (`damage` lines, one per
    /// wrecked hull): the car's describes `car`, or its wrecked placeholder.
    pub fleet: Fleet,
    /// The player's own pins on the M map (`mark` lines); none in a save from
    /// before them.
    pub marks: Pins,
    /// The players' own pen strokes on the M map (`stroke` lines); none in a
    /// save from before them.
    pub strokes: Strokes,
    /// The Zone sites on the map (`sites` line); a save from before the line
    /// shows those in its surveyed cells.
    pub sites: SitesFound,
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
        let mut remains: String = self.remains.records().iter().map(remains_line).collect();
        remains.push_str(&fallen_line(&self.remains));
        let nuts = self.nuts.remaining();
        let mut impacts = String::new();
        for mark in self.bald_impacts.records() {
            let _ = writeln!(
                impacts,
                "{BALD_IMPACT} {} {} {} {}",
                mark.id, mark.bald, mark.at.x, mark.at.y
            );
        }
        let claimed: String = Hoard::ALL
            .into_iter()
            .filter_map(|hoard| claimed_line(&self.claimed, hoard))
            .collect();
        let carried = things_line(CARRIED, self.carried.carried());
        let stashed = things_line(STASHED, self.stashed.items());
        let placed: String = self.placed.placed().iter().map(placed_line).collect();
        let dropped: String = self.dropped.lying().iter().map(dropped_line).collect();
        let wrecks: String = self.wrecks.records().iter().map(wreck_line).collect();
        let damage = damage_lines(&self.fleet);
        let marks = self.marks.to_lines(MARK);
        let strokes = self.strokes.to_lines(STROKE);
        let sites: Vec<String> = self.sites.0.iter().map(u8::to_string).collect();
        let sites = format!("{SITES} {}\n", sites.join(" ")).replace(" \n", "\n");
        let chapter = match (self.chapter_one, self.epilogue_owed) {
            (true, false) => "chapter1 done\n",
            (true, true) => "chapter1 epilogue\n",
            (false, _) => "",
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
            "{HEADER}\nsaved {}\nhours {}\nstalker {x} {y} {z}\ncar {cx} {cy} {cz} {}\n{carrier}{found}{remains}{impacts}{claimed}{carried}{stashed}{placed}{dropped}{wrecks}{damage}{marks}{strokes}{sites}{chapter}{chapter_four}{finished}{NUTS} {nuts}\nsurveyed {surveyed}\n",
            self.saved_at, self.hours, self.car_yaw
        )
    }

    pub fn from_text(text: &str) -> Option<Self> {
        // Optional records may appear anywhere. A damaged record is dropped
        // without losing the save.
        fn key<'a>(line: &&'a str) -> &'a str {
            line.split(' ').next().unwrap_or_default()
        }
        let (remains, lines): (Vec<&str>, Vec<&str>) =
            text.lines().partition(|line| key(line) == REMAINS);
        let (fallen, lines): (Vec<&str>, Vec<&str>) =
            lines.into_iter().partition(|line| key(line) == FALLEN);
        let (impacts, lines): (Vec<&str>, Vec<&str>) =
            lines.into_iter().partition(|line| key(line) == BALD_IMPACT);
        let (pouch, lines): (Vec<&str>, Vec<&str>) =
            lines.into_iter().partition(|line| key(line) == NUTS);
        let (claimed, lines): (Vec<&str>, Vec<&str>) =
            lines.into_iter().partition(|line| key(line) == CLAIMED);
        let (carried, lines): (Vec<&str>, Vec<&str>) =
            lines.into_iter().partition(|line| key(line) == CARRIED);
        let (stashed, lines): (Vec<&str>, Vec<&str>) =
            lines.into_iter().partition(|line| key(line) == STASHED);
        let (placed, lines): (Vec<&str>, Vec<&str>) =
            lines.into_iter().partition(|line| key(line) == PLACED);
        let (dropped, lines): (Vec<&str>, Vec<&str>) =
            lines.into_iter().partition(|line| key(line) == DROPPED);
        let (wrecks, lines): (Vec<&str>, Vec<&str>) =
            lines.into_iter().partition(|line| key(line) == WRECK);
        let (damage, lines): (Vec<&str>, Vec<&str>) =
            lines.into_iter().partition(|line| key(line) == DAMAGE);
        let (marks, lines): (Vec<&str>, Vec<&str>) =
            lines.into_iter().partition(|line| key(line) == MARK);
        let (strokes, lines): (Vec<&str>, Vec<&str>) =
            lines.into_iter().partition(|line| key(line) == STROKE);
        let (sites, lines): (Vec<&str>, Vec<&str>) =
            lines.into_iter().partition(|line| key(line) == SITES);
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
        let (chapter_one, epilogue_owed) = match field("chapter1", true).flatten() {
            Some("done") => (true, false),
            Some("epilogue") => (true, true),
            Some(_) => return None,
            None => (false, false),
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
        let surveyed: Vec<bool> = field("surveyed", false)??
            .chars()
            .map(|cell| match cell {
                '0' => Some(false),
                '1' => Some(true),
                _ => None,
            })
            .collect::<Option<_>>()?;
        let sites = match sites.first() {
            Some(line) => SitesFound(
                line.split_whitespace()
                    .skip(1)
                    .filter_map(|index| index.parse().ok())
                    .collect(),
            ),
            None => survey_from_cells(surveyed.clone())
                .map(|explored| SitesFound::surveyed(&explored))
                .unwrap_or_default(),
        };
        let (strokes, bad_lines) = Strokes::from_lines(STROKE, &strokes);
        for line in bad_lines {
            warn!("{line}");
        }
        Some(Self {
            hours,
            stalker: Vec3::new(x, y, z),
            car: Vec3::new(cx, cy, cz),
            car_yaw,
            carrier,
            found,
            chapter_one,
            epilogue_owed,
            chapter_four,
            finished,
            saved_at,
            surveyed,
            remains: read_remains(&remains, &fallen),
            bald_impacts: read_impacts(&impacts),
            nuts: pouch
                .iter()
                .find_map(|line| line.split_once(' ')?.1.trim().parse::<u8>().ok())
                .map(NutPouch::with_count)
                .unwrap_or_default(),
            claimed: claimed
                .iter()
                .filter_map(|line| claims(line))
                .flatten()
                .collect(),
            carried: carried
                .iter()
                .find_map(|line| listed_things(line))
                .map(Inventory::from_iter)
                .unwrap_or_default(),
            stashed: stashed
                .iter()
                .find_map(|line| listed_things(line))
                .map(Stored::from_iter)
                .unwrap_or_default(),
            placed: placed.iter().filter_map(|line| placed_prop(line)).collect(),
            dropped: dropped
                .iter()
                .filter_map(|line| dropped_thing(line))
                .collect(),
            wrecks: read_wrecks(&wrecks),
            fleet: read_damage(&damage),
            marks: Pins::from_lines(MARK, &marks),
            strokes,
            sites,
        })
    }
}

fn read_impacts(lines: &[&str]) -> BaldImpacts {
    let mut marks = BaldImpacts::default();
    for line in lines {
        let words: Vec<_> = line.split_whitespace().collect();
        if let [_, id, bald, x, z] = words.as_slice()
            && let (Ok(id), Ok(bald), Some(x), Some(z)) =
                (id.parse(), bald.parse(), finite(x), finite(z))
        {
            marks.insert(BaldImpact {
                id,
                bald,
                at: Vec2::new(x, z),
            });
        }
    }
    marks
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

/// `<word> <hoard> <id>...` (`carried`, `stashed`), or nothing when there are
/// no things.
fn things_line(word: &str, things: &[Collectible]) -> String {
    let things: Vec<String> = things
        .iter()
        .map(|item| {
            let spot = match item.hoard {
                Hoard::Prop => spot_words(item.id),
                _ => String::new(),
            };
            format!("{} {}{spot}", item.hoard.word(), item.id)
        })
        .collect();
    if things.is_empty() {
        String::new()
    } else {
        format!("{word} {}\n", things.join(" "))
    }
}

/// ` <x0> <z0>`: where carryable row `row` was baked, to 2 decimals.
fn spot_words(row: u16) -> String {
    baked_spot(row).map_or_else(String::new, |at| format!(" {:.2} {:.2}", at.x, at.y))
}

/// The row a saved prop means: by its baked spot when the save gives one
/// (`None` when no carryable row lies there any more), else by its id.
fn saved_row(row: &str, spot: Option<(&str, &str)>) -> Option<Option<u16>> {
    let row: u16 = row.parse().ok()?;
    Some(match spot {
        Some((x0, z0)) => resolve_prop(row, Vec2::new(finite(x0)?, finite(z0)?)),
        None => Some(row),
    })
}

/// What one `carried` or `stashed` line lists; none when any part of it is
/// damaged. A prop whose baked spot holds no carryable row any more is
/// dropped alone.
fn listed_things(line: &str) -> Option<Vec<Collectible>> {
    let mut words = line.split_whitespace().skip(1).peekable();
    words.peek()?;
    let mut things = Vec::new();
    while let Some(word) = words.next() {
        let hoard = Hoard::from_word(word)?;
        let id = words.next()?;
        // A prop's baked spot follows its id; no hoard's word is a number.
        let spot = match words.peek() {
            Some(next) if hoard == Hoard::Prop && next.parse::<f32>().is_ok() => {
                Some((words.next()?, words.next()?))
            }
            _ => None,
        };
        if let Some(id) = saved_row(id, spot)? {
            things.push(Collectible { hoard, id });
        }
    }
    Some(things)
}

/// `placed <row> <x0> <z0> <x> <z> <yaw>`.
fn placed_line(mark: &Placed) -> String {
    format!(
        "{PLACED} {}{} {} {} {}\n",
        mark.row,
        spot_words(mark.row),
        mark.at.x,
        mark.at.y,
        mark.yaw
    )
}

/// One `placed` line's prop, either form; none when it is damaged or its
/// baked spot holds no carryable row any more (`PlacedProps` also drops a
/// row that is no carryable prop as it collects them).
fn placed_prop(line: &str) -> Option<Placed> {
    let words: Vec<&str> = line.split_whitespace().collect();
    let (row, spot, [x, z, yaw]) = match words.as_slice() {
        [_, row, x0, z0, x, z, yaw] => (row, Some((*x0, *z0)), [x, z, yaw]),
        [_, row, x, z, yaw] => (row, None, [x, z, yaw]),
        _ => return None,
    };
    Some(Placed {
        row: saved_row(row, spot)??,
        at: Vec2::new(finite(x)?, finite(z)?),
        yaw: finite(yaw)?,
    })
}

/// `dropped <hoard> <id> <x> <z>`.
fn dropped_line((item, at): &(Collectible, Vec2)) -> String {
    format!(
        "{DROPPED} {} {} {} {}\n",
        item.hoard.word(),
        item.id,
        at.x,
        at.y
    )
}

/// One `dropped` line's thing and place; none when it is damaged or names a
/// prop (props are placed, never dropped).
fn dropped_thing(line: &str) -> Option<(Collectible, Vec2)> {
    let [_, hoard, id, x, z] = line.split_whitespace().collect::<Vec<_>>()[..] else {
        return None;
    };
    let hoard = Hoard::from_word(hoard).filter(|&hoard| hoard != Hoard::Prop)?;
    Some((
        Collectible {
            hoard,
            id: id.parse().ok()?,
        },
        Vec2::new(finite(x)?, finite(z)?),
    ))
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

/// `fallen <slot>...`, or nothing while no mutant has fallen.
fn fallen_line(log: &RemainsLog) -> String {
    let slots: Vec<String> = log.fallen().iter().map(u16::to_string).collect();
    if slots.is_empty() {
        String::new()
    } else {
        format!("{FALLEN} {}\n", slots.join(" "))
    }
}

/// The groups the `remains` lines hold and the mutants the `fallen` lines
/// name; a line that doesn't read is dropped, as is a second group under an
/// id already read, and a word that isn't a slot. The groups are normalised
/// to creation order and one Arthur candle per grinder first
/// (`RemainsLog::restored`), so the lines' order never changes the log of a
/// valid save; only a save that repeats an id is order-dependent, as the
/// first group under an id is the one kept.
fn read_remains(lines: &[&str], fallen: &[&str]) -> RemainsLog {
    let mut records = Vec::with_capacity(lines.len());
    for line in lines {
        match remains_record(line) {
            Some(record) => records.push(record),
            None => warn!("Dropped a damaged line from a save: {line}"),
        }
    }
    let mut log = RemainsLog::restored(records);
    for slot in fallen
        .iter()
        .flat_map(|line| line.split_whitespace().skip(1))
    {
        match slot.parse() {
            Ok(slot) => log.fall(slot),
            Err(_) => warn!("Dropped a damaged fallen slot from a save: {slot}"),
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

/// `wreck <id> <hull> <kind> <anomaly> <seed> <x> <z> <yaw> <cx> <cz>`.
fn wreck_line(record: &WreckRecord) -> String {
    let WreckRecord {
        id,
        hull,
        kind,
        anomaly,
        seed,
        at,
        yaw,
        center,
    } = record;
    format!(
        "{WRECK} {id} {} {} {anomaly} {seed} {} {} {} {} {}\n",
        hull.word(),
        kind_word(*kind),
        at.x,
        at.y,
        heading(*yaw),
        center.x,
        center.y
    )
}

/// A wreck's heading to a tenth of a milliradian, so a hull that faced
/// straight down an axis saves as `0` rather than a float's leftover.
fn heading(yaw: f32) -> f32 {
    // Adding 0.0 turns a rounded -0.0 into 0.0.
    (yaw * 1e4).round() / 1e4 + 0.0
}

/// The wrecks the lines hold; a line that doesn't read is dropped, as is a
/// second wreck under an id already read.
fn read_wrecks(lines: &[&str]) -> WreckLog {
    let mut log = WreckLog::default();
    for line in lines {
        match wreck_record(line) {
            Some(record) => {
                log.insert(record);
            }
            None => warn!("Dropped a damaged line from a save: {line}"),
        }
    }
    log
}

fn wreck_record(line: &str) -> Option<WreckRecord> {
    let mut words = line.split_whitespace().skip(1);
    let id = words.next()?.parse().ok()?;
    let hull = HullKind::from_word(words.next()?)?;
    let kind = kind_from_word(words.next()?)?;
    let anomaly = words.next()?.parse().ok()?;
    let seed = words.next()?.parse().ok()?;
    let rest: Vec<&str> = words.collect();
    let [x, z, yaw, cx, cz] = numbers(&rest.join(" "))?;
    Some(WreckRecord {
        id,
        hull,
        kind,
        anomaly,
        seed,
        at: Vec2::new(x, z),
        yaw,
        center: Vec2::new(cx, cz),
    })
}

/// `damage <hull> wrecked`, one per wrecked hull.
fn damage_lines(fleet: &Fleet) -> String {
    [HullKind::Car, HullKind::Carrier, HullKind::Galosh]
        .into_iter()
        .filter(|&hull| fleet.of(hull).wrecked)
        .map(|hull| format!("{DAMAGE} {} wrecked\n", hull.word()))
        .collect()
}

/// The wrecked hulls the lines hold; a line that doesn't read is dropped.
fn read_damage(lines: &[&str]) -> Fleet {
    let mut fleet = Fleet::default();
    for line in lines {
        match damage(line) {
            Some(hull) => fleet.of_mut(hull).wrecked = true,
            None => warn!("Dropped a damaged line from a save: {line}"),
        }
    }
    fleet
}

fn damage(line: &str) -> Option<HullKind> {
    let words: Vec<&str> = line.split_whitespace().skip(1).collect();
    let [hull, "wrecked"] = words.as_slice() else {
        return None;
    };
    HullKind::from_word(hull)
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

/// The save's text format as `gt_save` writes and reads it: the same
/// `key values` lines, so every save written before still loads.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ProgressCodec;

impl gt_save::SaveCodec<Progress> for ProgressCodec {
    fn encode(&self, progress: &Progress) -> Result<String, String> {
        Ok(progress.to_text())
    }

    fn decode(&self, text: &str) -> Result<Progress, String> {
        Progress::from_text(text).ok_or_else(|| "a damaged save".to_owned())
    }
}

#[cfg(test)]
/// A representative save with wrecks, remains, and a finished Chapter 1.
pub(crate) fn sample() -> Progress {
    Progress {
        hours: 31.25,
        stalker: Vec3::new(840.5, 2.25, -113.0),
        car: Vec3::new(-12.0, 0.5, 400.125),
        car_yaw: -1.5,
        carrier: Some((Vec2::new(-356.0, -588.5), 4.75)),
        found: vec![3, 9, 12],
        chapter_one: true,
        epilogue_owed: false,
        chapter_four: false,
        finished: [1].into(),
        saved_at: 1_764_500_000,
        surveyed: crate::world::new_survey().cells().map(|_| false).collect(),
        remains: sample_remains(),
        bald_impacts: BaldImpacts::default(),
        nuts: NutPouch::default(),
        claimed: [(Hoard::Artifact, 2), (Hoard::Artifact, 17)]
            .into_iter()
            .collect(),
        carried: Inventory::default(),
        stashed: Stored::default(),
        placed: PlacedProps::default(),
        dropped: Dropped::default(),
        wrecks: sample_wrecks(),
        fleet: sample_fleet(),
        marks: Pins::default(),
        strokes: Strokes::default(),
        sites: SitesFound([2, 5].into()),
    }
}

#[cfg(test)]
#[test]
fn bald_impacts_round_trip_without_breaking_old_or_damaged_records() {
    let mut progress = sample();
    assert!(
        Progress::from_text(&progress.to_text())
            .unwrap()
            .bald_impacts
            .records()
            .is_empty()
    );
    for (id, bald, at) in [
        (3, 0, Vec2::new(-16.25, 13.5)),
        (9, 41, Vec2::new(-1425.8, -421.2)),
    ] {
        progress.bald_impacts.insert(BaldImpact { id, bald, at });
    }
    let text = progress.to_text().replacen(
        "surveyed ",
        "bald_impact 11 41 NaN -6\nbald_impact broken\nsurveyed ",
        1,
    );
    assert_eq!(Progress::from_text(&text), Some(progress));
}

#[cfg(test)]
#[test]
fn older_saves_load_with_a_full_pouch_and_new_saves_keep_the_exact_count() {
    let old_text = sample().to_text().replace("nuts 60\n", "");
    let loaded = Progress::from_text(&old_text).expect("an old save still loads");
    let full = loaded.to_text();
    assert!(
        full.lines().any(|line| line == "nuts 60"),
        "the old save starts full"
    );
    for remaining in [0, 7, 59] {
        let line = format!("nuts {remaining}");
        let text = full.replace("nuts 60", &line);
        assert!(
            Progress::from_text(&text)
                .expect("a save with a pouch still loads")
                .to_text()
                .lines()
                .any(|value| value == line),
            "round trip loses the pouch count {remaining}"
        );
    }
}

#[cfg(test)]
/// The car pressed by a bald and the galosh flipped by a whirl.
fn sample_wrecks() -> WreckLog {
    use crate::zone::{AnomalyKind, sample_wreck};

    let mut log = WreckLog::default();
    log.insert(sample_wreck(2));
    log.insert(WreckRecord {
        hull: HullKind::Galosh,
        kind: AnomalyKind::MerryGhost,
        anomaly: 30,
        seed: 9,
        ..sample_wreck(5)
    });
    log
}

#[cfg(test)]
/// The car and the galosh wrecked, the carrier whole.
fn sample_fleet() -> Fleet {
    use crate::zone::Condition;
    let wrecked = Condition { wrecked: true };
    Fleet {
        car: wrecked,
        carrier: Condition::default(),
        galosh: wrecked,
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

    fn progress() -> Progress {
        sample()
    }

    fn remains_ids(progress: &Progress) -> Vec<u64> {
        progress.remains.records().iter().map(|r| r.id).collect()
    }

    #[test]
    fn the_codec_writes_and_reads_the_same_text_format() {
        use gt_save::SaveCodec;

        let progress = progress();
        let text = ProgressCodec.encode(&progress).expect("written");
        assert_eq!(text, progress.to_text(), "the file format is unchanged");
        assert_eq!(ProgressCodec.decode(&text), Ok(progress));
        let v1 =
            "roadside-picnic progress 1\nhours 9\nstalker 1 2 3\ncar 4 5 6 0.5\nsurveyed 0101\n";
        assert!(ProgressCodec.decode(v1).is_ok(), "a v1 save still loads");
        assert!(ProgressCodec.decode("garbage").is_err());
    }

    #[test]
    fn seeded_remains_old_save_round_trips() {
        let old = Progress::from_text(V2_WITHOUT_REMAINS).expect("an old save");
        assert_eq!(
            old.to_text(),
            V2_WITHOUT_REMAINS
                .replace("chapter1", "sites\nchapter1")
                .replace("surveyed ", "nuts 60\nsurveyed "),
        );
        assert_eq!(Progress::from_text(&old.to_text()), Some(old));
    }

    #[test]
    fn a_persons_death_record_reads_back_from_the_save() {
        use crate::player::{Cause, DeathMotion, DeathOutcome, Who};
        use crate::zone::AnomalyKind;
        let grinder = 42; // The sample save already has Arthur's candle at row 41.
        let outcome = DeathOutcome {
            who: Who::Arthur,
            cause: Cause::Anomaly {
                kind: AnomalyKind::MeatGrinder,
                index: grinder,
            },
            at: Vec3::new(12.0, 3.0, -300.0),
            anomaly_index: Some(grinder),
            position: Vec3::new(12.5, 3.0, -300.75),
            yaw: -0.25,
            pose: DeathMotion::Grinder,
        };
        let mut saved = progress();
        let id = saved.remains.next_id();
        let record = crate::zone::remains::death_record(&outcome, id).expect("a candle");
        assert!(saved.remains.insert(record.clone()));
        let read = Progress::from_text(&saved.to_text()).expect("reads");
        assert_eq!(read.remains.records().last(), Some(&record));
        assert_eq!(read, saved);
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
    fn an_owed_epilogue_round_trips_and_a_done_chapter_owes_none() {
        let mut saved = Progress {
            chapter_one: true,
            epilogue_owed: true,
            ..progress()
        };
        let owed = saved.to_text();
        assert!(owed.contains("\nchapter1 epilogue\n"));
        assert!(!owed.contains("chapter1 done"));
        assert_eq!(Progress::from_text(&owed), Some(saved.clone()));
        saved.epilogue_owed = false;
        let done = saved.to_text();
        assert!(done.contains("\nchapter1 done\n"));
        assert_eq!(Progress::from_text(&done), Some(saved));
        let bare = owed.replace("finished 1\n", "");
        let read = Progress::from_text(&bare).expect("reads");
        assert!(
            read.finished.contains(&1),
            "an owed chapter has been finished"
        );
        let unknown = owed.replace("chapter1 epilogue", "chapter1 later");
        assert_eq!(Progress::from_text(&unknown), None);
    }

    #[test]
    // map-site-tests: the sites line round trips, empty too, and an old save
    // without it shows the sites in the cells it surveyed.
    fn the_sites_found_round_trip_and_an_old_save_derives_them() {
        let mut saved = progress();
        assert!(saved.to_text().contains("\nsites 2 5\n"));
        saved.sites = SitesFound::default();
        let text = saved.to_text();
        assert!(text.contains("\nsites\n"));
        assert_eq!(Progress::from_text(&text), Some(saved.clone()));
        // An old save: no line, but the whole Zone surveyed.
        saved.surveyed = vec![true; saved.surveyed.len()];
        let old = saved.to_text().replace("sites\n", "");
        assert!(!old.contains("sites"));
        let read = Progress::from_text(&old).expect("an old save loads");
        let all = SitesFound::surveyed(&survey_from_cells(saved.surveyed).expect("a survey"));
        assert!(!all.0.is_empty());
        assert_eq!(read.sites, all);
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
        assert!(restored.is_none_or(|cells| survey_from_cells(cells).is_none()));
    }

    #[test]
    fn map_marks_round_trip_in_a_save_and_old_saves_read_without_them() {
        let mut saved = progress();
        assert!(!saved.to_text().contains("mark"), "none written for none");
        saved.marks.place([-512.5, 80.25], "camp by the well");
        saved.marks.place([30.0, -7.0], "line one\nsurveyed 1\\ x");
        let text = saved.to_text();
        assert_eq!(text.matches("\nmark ").count(), 2);
        let read = Progress::from_text(&text).expect("a save");
        assert_eq!(read.marks, saved.marks, "the same pins and notes");
        assert_eq!(read, saved);
        // A save from before the marks has none and reads as ever.
        let old = Progress::from_text(V2_WITHOUT_REMAINS).expect("an old save");
        assert!(old.marks.pins().is_empty());
        assert_eq!(old.found, vec![3, 9, 12]);
    }

    #[test]
    fn pen_strokes_round_trip_in_a_save_and_old_saves_read_without_them() {
        let mut saved = progress();
        assert!(!saved.to_text().contains("stroke"), "none written for none");
        // A mark too, so the order below is really compared: with no `mark`
        // line in the save, `find("\nmark ")` is `None` and any stroke line
        // passes.
        assert!(
            saved.marks.place([-512.0, 80.0], "camp"),
            "a mark to order the strokes against"
        );
        saved.strokes.place(0, &[[-512.5, 80.25], [-500.0, 90.0]]);
        saved.strokes.place(4, &[[30.0, -7.0], [1.0, 2.0]]);
        let text = saved.to_text();
        assert_eq!(text.matches("\nstroke ").count(), 2, "one line each");
        assert_eq!(text.matches("\nmark ").count(), 1, "and the mark's own");
        assert!(
            text.find("\nstroke ").unwrap_or(0) > text.find("\nmark ").unwrap_or(0),
            "the strokes follow the marks"
        );
        let read = Progress::from_text(&text).expect("a save");
        assert_eq!(read.strokes, saved.strokes, "the same strokes");
        assert_eq!(read, saved);
        // A damaged stroke line is dropped alone: the save still reads.
        let damaged = text.replace(
            "stroke 0 -512.5 80.25 -500 90",
            "stroke 0 -512.5 80.25 NaN 90",
        );
        assert_ne!(damaged, text, "the line was there to damage");
        let read = Progress::from_text(&damaged).expect("the save still reads");
        assert_eq!(read.strokes.strokes().len(), 1, "the sound one stays");
        // A save from before the strokes has none and reads as ever.
        let old = Progress::from_text(V2_WITHOUT_REMAINS).expect("an old save");
        assert!(old.strokes.is_empty());
        assert_eq!(old.found, vec![3, 9, 12]);
    }

    #[test]
    fn a_saved_map_reads_and_writes_back_byte_for_byte() {
        // The save text of the pins and strokes is the game's own: two mark
        // lines (one with an escaped backslash, one with an empty note) and two
        // stroke lines, read and written again, are the same bytes in the same
        // place.
        let marks = "mark -512.5 80.25 camp by the \\\\ well\nmark 30 -7 \n";
        let strokes = "stroke 0 -512.5 80.25 -500 90\nstroke 4 30 -7 1 2 3 4\n";
        let text = sample().to_text();
        let (before, after) = text
            .split_once("\nsites ")
            .expect("the sites line follows the map's marks");
        let mut with_map = String::new();
        with_map.push_str(before);
        with_map.push('\n');
        with_map.push_str(marks);
        with_map.push_str(strokes);
        with_map.push_str("sites ");
        with_map.push_str(after);
        let read = Progress::from_text(&with_map).expect("a save");
        assert_eq!(read.marks.pins().len(), 2);
        assert_eq!(read.marks.pins()[0].note, "camp by the \\ well");
        assert_eq!(read.marks.pins()[1].note, "");
        assert_eq!(read.strokes.strokes().len(), 2);
        assert_eq!(read.to_text(), with_map, "written back byte for byte");
    }

    /// A v2 save from before remains, as the game wrote it.
    const V2_WITHOUT_REMAINS: &str = "roadside-picnic progress 2\nsaved 1764500000\nhours 31.25\nstalker 840.5 2.25 -113\ncar -12 0.5 400.125 -1.5\ncarrier -356 -588.5 4.75\nfound 3 9 12\nchapter1 done\nfinished 1\nsurveyed 0110\n";

    #[test]
    fn a_save_without_remains_reads_and_only_adds_the_default_pouch() {
        let read = Progress::from_text(V2_WITHOUT_REMAINS).expect("a v2 save reads");
        assert!(read.remains.records().is_empty());
        assert_eq!(read.found, vec![3, 9, 12]);
        assert_eq!(
            read.to_text(),
            V2_WITHOUT_REMAINS
                .replace("chapter1", "sites\nchapter1")
                .replace("surveyed ", "nuts 60\nsurveyed "),
        );
        let v1 = "roadside-picnic progress 1\nhours 9\nstalker 1 2 3\ncar 4 5 6 0.5\nsurveyed 01\n";
        let read = Progress::from_text(v1).expect("a v1 save reads");
        assert!(read.remains.records().is_empty());
        assert!(!read.to_text().contains("remains"));
    }

    #[test]
    fn remains_are_written_after_the_found_anomalies_oldest_first() {
        let saved = Progress {
            claimed: Claimed::default(),
            wrecks: WreckLog::default(),
            fleet: Fleet::default(),
            ..progress()
        };
        let text = saved.to_text();
        assert!(
            text.contains(
                "\nfound 3 9 12\nremains 4 gear 7 red -120.5 64.25 1.5\nremains 11 candle 41 arthur 12 -300.75 -0.25 0.5 2 1\nsites 2 5\nchapter1 done\n"
            ),
            "{text}"
        );
        assert_eq!(Progress::from_text(&text), Some(saved));
    }

    #[test]
    // The mutants and machines the anomalies took lie in the remains log;
    // the fallen line keeps every mutant taken, lying or long sunk out.
    fn creature_bodies_and_the_fallen_read_back_as_written() {
        use crate::world::CreatureKind;
        use crate::zone::remains::{CreatureBody, Pose};

        let mut saved = progress();
        let mutt = CreatureBody {
            species: CreatureKind::Mutt,
            anomaly: 41,
            at: Vec2::new(-310.25, 42.5),
            yaw: 0.75,
            side: -1.0,
            pose: Pose::HalfSunk,
            slot: Some(12),
        };
        assert_eq!(saved.remains.lay(mutt), 12);
        saved.remains.lay(CreatureBody {
            species: CreatureKind::Clawdrone,
            pose: Pose::Scorched,
            side: 1.0,
            slot: None,
            ..mutt
        });
        saved.remains.fall(30);
        let text = saved.to_text();
        assert!(
            text.contains(
                "remains 12 carcass 41 mutt -310.25 42.5 0.75 -1 2 12\nremains 13 scrap 41 clawdrone -310.25 42.5 0.75 1 3\nfallen 12 30\n"
            ),
            "{text}"
        );
        assert_eq!(Progress::from_text(&text), Some(saved.clone()));
        let damaged = text.replace("fallen 12 30", "fallen 12 x 30\nfallen");
        assert_eq!(Progress::from_text(&damaged), Some(saved.clone()));
        let foreign = text.replace("clawdrone", "gremlin");
        let read = Progress::from_text(&foreign).expect("the save still reads");
        assert_eq!(remains_ids(&read), [4, 11, 12]);
        let old = Progress::from_text(V2_WITHOUT_REMAINS).expect("a v2 save reads");
        assert!(old.remains.fallen().is_empty());
        assert!(!old.to_text().contains("fallen"));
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

    /// `text` with `lines` added after the found anomalies' line.
    fn with_remains(text: &str, lines: &[String]) -> String {
        let block: String = lines.concat();
        text.replacen("\nsites", &format!("\n{block}sites"), 1)
    }

    /// Arthur's candle at grinder row 41, laid under `id` at `at` and `yaw`.
    fn candle(id: u64, at: Vec2, yaw: f32) -> RemainsRecord {
        RemainsRecord {
            id,
            kind: RemainsKind::Candle,
            anomaly: 41,
            of: Victim::Arthur,
            at,
            yaw,
            shape: Vec::new(),
        }
    }

    #[test]
    // An old save can hold Arthur's candle twice at one grinder, laid before
    // retries stopped adding one, in any line order: loading keeps the first
    // laid, its pose included, and writes one line back.
    fn an_old_saves_second_arthur_candle_folds_into_the_first_laid() {
        let mut saved = progress();
        saved.remains = RemainsLog::default();
        let base = saved.to_text();
        let original = candle(3, Vec2::new(12.0, -300.75), -0.25);
        let retry = candle(9, Vec2::new(13.5, -298.25), 1.0);
        let in_order = [remains_line(&original), remains_line(&retry)];
        let reversed = [remains_line(&retry), remains_line(&original)];
        let first = Progress::from_text(&with_remains(&base, &in_order)).expect("a save");
        let second = Progress::from_text(&with_remains(&base, &reversed)).expect("a save");
        assert_eq!(second, first, "the lines' order changes nothing");
        assert_eq!(first.remains.records(), [original]);
        let written = first.to_text();
        assert_eq!(
            written
                .lines()
                .filter(|line| line.starts_with("remains "))
                .count(),
            1,
            "{written}"
        );
        assert_eq!(Progress::from_text(&written), Some(first));
    }

    #[test]
    // A save at the cap holding a duplicate candle pair: the pair folds
    // before the caps see it, so no eviction happens and the same records
    // survive whichever order the lines stand in.
    fn a_save_at_the_cap_with_a_duplicate_candle_pair_reads_the_same_in_either_order() {
        use crate::zone::remains::{REMAINS_CAP, sample_record};

        let mut saved = progress();
        saved.remains = RemainsLog::default();
        let base = saved.to_text();
        let original = candle(2, Vec2::new(12.0, -300.75), -0.25);
        let retry = candle(17, Vec2::new(8.0, -290.0), 1.0);
        let mut lines: Vec<RemainsRecord> = (0..REMAINS_CAP as u64)
            .map(|id| match id {
                2 => original.clone(),
                17 => retry.clone(),
                id => sample_record(id),
            })
            .collect();
        let text_of = |lines: &[RemainsRecord]| {
            let lines: Vec<String> = lines.iter().map(remains_line).collect();
            with_remains(&base, &lines)
        };
        let first = Progress::from_text(&text_of(&lines)).expect("a save");
        lines.reverse();
        let second = Progress::from_text(&text_of(&lines)).expect("a save");
        assert_eq!(second, first, "the lines' order changes nothing");
        assert_eq!(first.remains.records().len(), REMAINS_CAP - 1);
        assert!(
            first.remains.records().contains(&original),
            "the first laid candle, its pose included, is the one kept"
        );
        assert!(!first.remains.records().contains(&retry));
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
            text.contains("0.5 2 1\nclaimed artifact 2 17\nwreck 2 car bald "),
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

    fn thing(hoard: Hoard, id: u16) -> Collectible {
        Collectible { hoard, id }
    }

    #[test]
    // The carried things follow the claims, in the order they were taken, and
    // an older save without the line carries nothing.
    fn the_carried_things_are_written_after_the_claims_in_order() {
        let mut saved = progress();
        saved.carried = [thing(Hoard::Artifact, 17), thing(Hoard::Stash, 2)]
            .into_iter()
            .collect();
        let text = saved.to_text();
        assert!(
            text.contains("claimed artifact 2 17\ncarried artifact 17 stash 2\nwreck 2 "),
            "{text}"
        );
        assert_eq!(Progress::from_text(&text), Some(saved.clone()));
        let moved = text
            .replace("carried artifact 17 stash 2\n", "")
            .replace("surveyed", "carried artifact 17 stash 2\nsurveyed");
        assert_eq!(Progress::from_text(&moved), Some(saved));
        let read = Progress::from_text(V2_WITHOUT_REMAINS).expect("a v2 save reads");
        assert_eq!(read.carried, Inventory::default());
        assert!(
            !progress().to_text().contains("carried"),
            "nothing, no line"
        );
    }

    #[test]
    // The stash follows the carried line, with the same codec: an artifact,
    // stash loot and a prop; an older save loads it empty, a repeat or a
    // thing past the cap is dropped.
    fn the_stashed_things_follow_the_carried_line_and_an_old_save_has_none() {
        let prop = props(1)[0];
        let mut saved = progress();
        saved.carried = [thing(Hoard::Artifact, 17)].into_iter().collect();
        saved.stashed = [
            thing(Hoard::Artifact, 2),
            thing(Hoard::Stash, 3),
            thing(Hoard::Prop, prop),
        ]
        .into_iter()
        .collect();
        let text = saved.to_text();
        let line = format!(
            "carried artifact 17\nstashed artifact 2 stash 3 prop {prop}{}\nwreck 2 ",
            spot_words(prop)
        );
        assert!(text.contains(&line), "{text}");
        assert_eq!(Progress::from_text(&text), Some(saved.clone()));
        let old = Progress::from_text(V2_WITHOUT_REMAINS).expect("a v2 save reads");
        assert_eq!(old.stashed, Stored::default());
        assert!(
            !progress().to_text().contains("stashed"),
            "nothing, no line"
        );

        let repeated = text.replace("stashed artifact 2 ", "stashed artifact 2 artifact 2 ");
        let read = Progress::from_text(&repeated).expect("it reads");
        assert_eq!(read.stashed, saved.stashed, "a repeat is dropped");
        let many: Vec<String> = (0..70).map(|id| format!("artifact {id}")).collect();
        let crowded = text.replace(
            "stashed artifact 2 stash 3",
            &format!("stashed {} stash 3", many.join(" ")),
        );
        let read = Progress::from_text(&crowded).expect("it reads");
        assert_eq!(read.stashed.items().len(), crate::zone::locker::CAPACITY);
    }

    /// The first `n` dressing rows that carry off.
    fn props(n: usize) -> Vec<u16> {
        (0..crate::world::dressing_row_count())
            .filter(|&id| crate::world::carryable(id).is_some())
            .take(n)
            .collect()
    }

    #[test]
    // A carried prop rides the carried line; placed props follow it, oldest
    // first; an older save has neither and writes back unchanged.
    fn carried_and_placed_props_read_back_after_the_carried_line() {
        let rows = props(3);
        let mut saved = progress();
        saved.carried = [thing(Hoard::Prop, rows[0])].into_iter().collect();
        saved.placed = [(rows[1], 12.5, -3.25, 1.5), (rows[2], -400.0, 80.75, 0.0)]
            .into_iter()
            .map(|(row, x, z, yaw)| Placed {
                row,
                at: Vec2::new(x, z),
                yaw,
            })
            .collect();
        let text = saved.to_text();
        let lines = format!(
            "carried prop {}{}\nplaced {}{} 12.5 -3.25 1.5\nplaced {}{} -400 80.75 0\nwreck 2 ",
            rows[0],
            spot_words(rows[0]),
            rows[1],
            spot_words(rows[1]),
            rows[2],
            spot_words(rows[2]),
        );
        assert!(text.contains(&lines), "{text}");
        assert!(spot_words(rows[0]).len() > 4, "a baked spot is written");
        assert_eq!(Progress::from_text(&text), Some(saved));
        let old = Progress::from_text(V2_WITHOUT_REMAINS).expect("a v2 save reads");
        assert_eq!(old.placed, PlacedProps::default());
        let plain = progress().to_text();
        assert!(!plain.contains("placed") && !plain.contains("prop"));
        let reread = Progress::from_text(&plain).expect("it reads");
        assert_eq!(reread.to_text(), plain, "an old save writes back unchanged");
    }

    /// The words of a `placed` line for `row` at `x0 z0` put at (1, 2).
    fn placed_words(row: u16, x0: f32, z0: f32) -> String {
        format!("placed {row} {x0:.2} {z0:.2} 1 2 0.5")
    }

    #[test]
    // A rebake renumbered the rows: a saved prop is found by its baked spot,
    // carried or placed; one whose spot holds no carryable row is dropped
    // alone, and what else the line carries stays.
    fn a_saved_prop_survives_a_renumbering_rebake() {
        let rows = props(2);
        let spot = baked_spot(rows[0]).expect("baked");
        let fixed = (0..crate::world::dressing_row_count())
            .find(|&id| crate::world::carryable(id).is_none())
            .expect("fixed dressing");
        let base = progress().to_text();
        let with = |lines: &str| base.replace("surveyed", &format!("{lines}surveyed"));
        // Saved under the other prop's id, or a fixed row's: the spot wins.
        for stale in [rows[1], fixed, 60_000] {
            let lines = format!(
                "carried artifact 17 prop {stale} {:.2} {:.2}\n",
                spot.x, spot.y
            );
            let read = Progress::from_text(&with(&lines)).expect("it reads");
            assert_eq!(
                read.carried.carried(),
                [thing(Hoard::Artifact, 17), thing(Hoard::Prop, rows[0])],
                "carried as {stale}"
            );
            let read =
                Progress::from_text(&with(&format!("{}\n", placed_words(stale, spot.x, spot.y))))
                    .expect("it reads");
            assert_eq!(read.placed.placed()[0].row, rows[0], "placed as {stale}");
        }
        // The row moved or was removed: nothing carryable lies there now.
        let gone = format!(
            "carried artifact 17 prop {} 99999.00 -99999.00\n{}\n",
            rows[0],
            placed_words(rows[0], 99_999.0, -99_999.0)
        );
        let read = Progress::from_text(&with(&gone)).expect("it reads");
        assert_eq!(read.carried.carried(), [thing(Hoard::Artifact, 17)]);
        assert_eq!(read.placed, PlacedProps::default());
        assert_eq!(
            read.claimed,
            progress().claimed,
            "the rest of the save stays"
        );
    }

    #[test]
    // A save from before the baked spots reads its props by id, and writes
    // the new form back.
    fn the_old_id_only_form_reads_by_id() {
        let rows = props(2);
        let old = format!(
            "carried prop {} artifact 17\nplaced {} 3.5 -4 0.25\n",
            rows[0], rows[1]
        );
        let base = progress().to_text();
        let read = Progress::from_text(&base.replace("surveyed", &format!("{old}surveyed")))
            .expect("it reads");
        assert_eq!(
            read.carried.carried(),
            [thing(Hoard::Prop, rows[0]), thing(Hoard::Artifact, 17)]
        );
        let mark = read.placed.placed()[0];
        assert_eq!(
            (mark.row, mark.at, mark.yaw),
            (rows[1], Vec2::new(3.5, -4.0), 0.25)
        );
        let written = read.to_text();
        assert!(written.contains(&format!(
            "carried prop {}{} artifact 17\n",
            rows[0],
            spot_words(rows[0])
        )));
        assert!(written.contains(&format!(
            "placed {}{} 3.5 -4 0.25\n",
            rows[1],
            spot_words(rows[1])
        )));
        assert_eq!(Progress::from_text(&written), Some(read));
    }

    #[test]
    fn a_bad_placed_line_is_dropped_alone() {
        let rows = props(2);
        let mut saved = progress();
        saved.placed = [Placed {
            row: rows[0],
            at: Vec2::new(1.0, 2.0),
            yaw: 0.5,
        }]
        .into_iter()
        .collect();
        let good = saved.to_text();
        let fixed = (0..crate::world::dressing_row_count())
            .find(|&id| crate::world::carryable(id).is_none())
            .expect("fixed dressing");
        for bad in [
            format!("placed {} 3 4", rows[1]),
            format!("placed {} 3 NaN 0", rows[1]),
            "placed x 3 4 0".to_string(),
            format!("placed {fixed} 3 4 0"),
            "placed 70000 3 4 0".to_string(),
            format!("placed {} 1 NaN 3 4 0", rows[1]),
            format!("placed {} 1 2 3 4", rows[1]),
        ] {
            let text = good.replace("surveyed", &format!("{bad}\nsurveyed"));
            let read = Progress::from_text(&text).expect("the save still reads");
            assert_eq!(read.placed, saved.placed, "{bad} dropped alone");
        }
    }

    #[test]
    fn a_bad_carried_line_is_dropped_and_the_save_still_reads() {
        let mut saved = progress();
        saved.carried = [thing(Hoard::Artifact, 17)].into_iter().collect();
        let good = saved.to_text();
        for bad in [
            "carried",
            "carried artifact",
            "carried artifact 3 stash",
            "carried cache 4",
            "carried artifact x",
            "carried artifact -4",
            "carried artifact 70000",
            "carried prop 5 1.5",
            "carried prop 5 1.5 NaN",
        ] {
            let text = good.replace("carried artifact 17", bad);
            let read = Progress::from_text(&text).expect("the save still reads");
            assert_eq!(read.carried, Inventory::default(), "{bad} dropped alone");
            assert_eq!(read.claimed, saved.claimed);
        }
    }

    #[test]
    // Dropped artifacts and loot follow the placed props, oldest first, and
    // read back where they lie; an older save has none and no line.
    fn dropped_things_are_saved_where_they_lie() {
        let mut saved = progress();
        saved.dropped = [
            (thing(Hoard::Artifact, 17), Vec2::new(12.5, -3.25)),
            (thing(Hoard::Stash, 2), Vec2::new(-400.0, 80.75)),
        ]
        .into_iter()
        .collect();
        let text = saved.to_text();
        assert!(
            text.contains("dropped artifact 17 12.5 -3.25\ndropped stash 2 -400 80.75\nwreck 2 "),
            "{text}"
        );
        assert_eq!(Progress::from_text(&text), Some(saved.clone()));
        let moved = text
            .replace(
                "dropped artifact 17 12.5 -3.25\ndropped stash 2 -400 80.75\n",
                "",
            )
            .replace(
                "surveyed",
                "dropped artifact 17 12.5 -3.25\ndropped stash 2 -400 80.75\nsurveyed",
            );
        assert_eq!(Progress::from_text(&moved), Some(saved));
        let read = Progress::from_text(V2_WITHOUT_REMAINS).expect("a v2 save reads");
        assert_eq!(read.dropped, Dropped::default());
        assert!(!progress().to_text().contains("dropped"), "none, no line");
    }

    #[test]
    fn a_bad_dropped_line_is_dropped_alone() {
        let mut saved = progress();
        saved.dropped = [(thing(Hoard::Artifact, 17), Vec2::new(1.0, 2.0))]
            .into_iter()
            .collect();
        let good = saved.to_text();
        for bad in [
            "dropped",
            "dropped artifact 3",
            "dropped artifact 3 1",
            "dropped artifact 3 1 2 3",
            "dropped cache 3 1 2",
            "dropped artifact x 1 2",
            "dropped artifact -3 1 2",
            "dropped artifact 70000 1 2",
            "dropped artifact 3 NaN 2",
            "dropped artifact 3 1 inf",
            "dropped prop 3 1 2",
        ] {
            let text = good.replace("chapter1", &format!("{bad}\nchapter1"));
            let read = Progress::from_text(&text).expect("the save still reads");
            assert_eq!(read.dropped, saved.dropped, "{bad} dropped alone");
        }
    }

    #[test]
    // More lines than the cap keep the newest, as `Dropped::lay` does.
    fn a_save_reads_its_newest_dropped_things_up_to_the_cap() {
        let lines: String = (0..40)
            .map(|id| format!("dropped artifact {id} {id} 1\n"))
            .collect();
        let text = progress()
            .to_text()
            .replace("chapter1", &format!("{lines}chapter1"));
        let read = Progress::from_text(&text).expect("the save reads");
        let ids: Vec<u16> = read
            .dropped
            .lying()
            .iter()
            .map(|(item, _)| item.id)
            .collect();
        assert_eq!(ids, (8..40).collect::<Vec<_>>());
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
    fn a_wreck_keeps_its_heading_to_a_tenth_of_a_milliradian() {
        use crate::zone::sample_wreck;

        let yaw_word = |yaw: f32| {
            let line = wreck_line(&WreckRecord {
                yaw,
                ..sample_wreck(1)
            });
            line.split(' ').nth(8).unwrap_or_default().to_owned()
        };
        assert_eq!(yaw_word(0.000_000_000_001_818_997_4), "0");
        assert_eq!(yaw_word(-0.000_000_01), "0", "no negative zero");
        assert_eq!(yaw_word(0.612_345_7), "0.6123");
        assert_eq!(yaw_word(-1.5), "-1.5");
    }

    #[test]
    fn wrecks_and_damage_are_written_after_the_remains_and_claims() {
        let saved = progress();
        let text = saved.to_text();
        assert!(
            text.contains(
                "-0.25 0.5 2 1\nclaimed artifact 2 17\nwreck 2 car bald 7 12345 -80.5 40.25 0.75 -81 42\nwreck 5 galosh ghost 30 9 -80.5 40.25 0.75 -81 42\ndamage car wrecked\ndamage galosh wrecked\nsites 2 5\nchapter1 done\n"
            ),
            "{text}"
        );
        assert_eq!(Progress::from_text(&text), Some(saved));
    }

    #[test]
    fn a_bad_wreck_or_damage_line_is_dropped_and_the_save_still_reads() {
        let good = progress().to_text();
        let read = |text: &str| Progress::from_text(text).expect("the save still reads");
        for bad in [
            "wreck",
            "wreck 3 car bald 7 1 2 3 4 5",
            "wreck 3 patrol bald 7 1 2 3 4 5 6",
            "wreck 3 car puddle 7 1 2 3 4 5 6",
            "wreck three car bald 7 1 2 3 4 5 6",
            "wreck 3 car bald -7 1 2 3 4 5 6",
            "wreck 3 car bald 7 -1 2 3 4 5 6",
            "wreck 3 car bald 7 1 2 NaN 4 5 6",
            "wreck 3 car bald 7 1 2 3 4 5 6 7",
        ] {
            let text = good.replace("wreck 5 ", &format!("{bad}\nwreck 5 "));
            assert_eq!(read(&text).wrecks, progress().wrecks, "{bad}");
        }
        for bad in [
            "damage",
            "damage carrier",
            "damage patrol wrecked",
            "damage carrier sunk",
            "damage carrier wrecked 0",
        ] {
            let text = good.replace("damage galosh ", &format!("{bad}\ndamage galosh "));
            assert_eq!(read(&text).fleet, progress().fleet, "{bad}");
        }
        // Out of place, good lines still count.
        let moved = good.replace("damage galosh wrecked\n", "");
        let moved = moved.replace("surveyed", "damage galosh wrecked\nsurveyed");
        assert_eq!(Progress::from_text(&moved), Some(progress()));
    }

    #[test]
    fn an_intact_fleet_and_no_wrecks_write_no_lines() {
        let mut saved = progress();
        saved.wrecks = WreckLog::default();
        saved.fleet = Fleet::default();
        let text = saved.to_text();
        assert!(
            !text.contains("wreck") && !text.contains("damage"),
            "{text}"
        );
        assert_eq!(Progress::from_text(&text), Some(saved));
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

    #[test]
    // A hangar prop rides the same lines as a baked one: carried, stashed and
    // placed read back by id and spot, with no line of their own.
    fn hangar_props_are_saved_on_the_carried_stashed_and_placed_lines() {
        use crate::world::LOOSE_FIRST;
        let [a, b, c] = [LOOSE_FIRST, LOOSE_FIRST + 1, LOOSE_FIRST + 2];
        let mut saved = progress();
        saved.carried = [thing(Hoard::Prop, a)].into_iter().collect();
        saved.stashed = [thing(Hoard::Prop, b)].into_iter().collect();
        saved.placed = [Placed {
            row: c,
            at: Vec2::new(851.5, -110.25),
            yaw: 0.5,
        }]
        .into_iter()
        .collect();
        let text = saved.to_text();
        assert!(
            text.contains(&format!("carried prop {a}{}\n", spot_words(a))),
            "{text}"
        );
        assert!(spot_words(a).len() > 4, "a spot is written");
        assert_eq!(Progress::from_text(&text), Some(saved));
        // The same prop with a spot that is not its own is dropped alone.
        let wrong = text.replace(&spot_words(a), " 1.00 1.00");
        let read = Progress::from_text(&wrong).expect("it reads");
        assert!(read.carried.carried().is_empty(), "no prop lies there");
    }
}
