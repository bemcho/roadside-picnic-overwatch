//! The seven save slots: the autosave, which overwrites itself, and the
//! player's six, each its own file in the `saves` folder.

use std::io;
#[cfg(not(target_arch = "wasm32"))]
use std::path::Path;

use super::progress::Progress;

/// How many slots the player saves into by hand.
pub(crate) const PLAYER_SLOTS: u8 = 6;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub(crate) enum Slot {
    Autosave,
    /// The player's slots, `1..=PLAYER_SLOTS`.
    Player(u8),
}

impl Slot {
    pub fn file_name(self) -> String {
        match self {
            Self::Autosave => "autosave.txt".into(),
            Self::Player(number) => format!("save-{number}.txt"),
        }
    }

    /// Every slot, the autosave first.
    fn all() -> impl Iterator<Item = Self> {
        std::iter::once(Self::Autosave).chain((1..=PLAYER_SLOTS).map(Self::Player))
    }
}

/// A slot with a file in it; `progress` is `None` when the game can't read
/// it (damaged, not UTF-8, no permission).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SlotInfo {
    pub slot: Slot,
    pub progress: Option<Progress>,
}

/// The slots that hold a file, newest first and unreadable ones last.
pub(crate) fn list() -> Vec<SlotInfo> {
    folder().map(|dir| list_in(&dir)).unwrap_or_default()
}

pub(crate) fn write(slot: Slot, progress: &Progress) -> io::Result<()> {
    write_in(&folder()?, slot, progress)
}

pub(crate) fn delete(slot: Slot) -> io::Result<()> {
    delete_in(&folder()?, slot)
}

/// The most recently saved progress, from whichever slot holds it.
pub(crate) fn newest() -> Option<Progress> {
    list().into_iter().find_map(|info| info.progress)
}

/// Moves the single save from before the slots into the autosave.
pub(crate) fn migrate() {
    if let Ok(data) = data_folder() {
        migrate_in(&data);
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn list_in(dir: &Path) -> Vec<SlotInfo> {
    let mut slots: Vec<SlotInfo> = Slot::all()
        .filter_map(|slot| read_slot(dir, slot))
        .collect();
    // Newest first; an unreadable save (None) sorts last.
    slots.sort_by_key(|info| {
        std::cmp::Reverse(info.progress.as_ref().map(|progress| progress.saved_at))
    });
    slots
}

/// The slot's file, if it has one. One the game can't read is still listed,
/// so the player sees it before saving over it.
#[cfg(not(target_arch = "wasm32"))]
fn read_slot(dir: &Path, slot: Slot) -> Option<SlotInfo> {
    let path = dir.join(slot.file_name());
    let progress = match std::fs::read(&path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return None,
        Err(_) => None,
        Ok(bytes) => String::from_utf8(bytes)
            .ok()
            .and_then(|text| Progress::from_text(&text))
            .map(|progress| dated(progress, &path)),
    };
    Some(SlotInfo { slot, progress })
}

/// A v1 save holds no date: its file's modification time stands in, for
/// the lists to show and sort by.
#[cfg(not(target_arch = "wasm32"))]
fn dated(progress: Progress, path: &Path) -> Progress {
    if progress.saved_at != 0 {
        return progress;
    }
    let modified = std::fs::metadata(path)
        .and_then(|meta| meta.modified())
        .ok()
        .and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |since| since.as_secs());
    Progress {
        saved_at: modified,
        ..progress
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
fn read_in(dir: &Path, slot: Slot) -> io::Result<Progress> {
    let text = std::fs::read_to_string(dir.join(slot.file_name()))?;
    Progress::from_text(&text)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "a damaged save"))
}

/// Writes beside the slot's file, then swaps it in, so a crash never leaves
/// half a file.
#[cfg(not(target_arch = "wasm32"))]
fn write_in(dir: &Path, slot: Slot, progress: &Progress) -> io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join(slot.file_name());
    let fresh = path.with_extension("tmp");
    std::fs::write(&fresh, progress.to_text())?;
    std::fs::rename(fresh, path)
}

#[cfg(not(target_arch = "wasm32"))]
fn delete_in(dir: &Path, slot: Slot) -> io::Result<()> {
    std::fs::remove_file(dir.join(slot.file_name()))
}

/// `data` is the game's own data folder, which holds `saves/`.
#[cfg(not(target_arch = "wasm32"))]
fn migrate_in(data: &Path) {
    let old = data.join("progress.txt");
    let saves = data.join(SAVES);
    if !old.exists() || saves.join(Slot::Autosave.file_name()).exists() {
        return;
    }
    let moved = std::fs::create_dir_all(&saves)
        .and_then(|()| std::fs::rename(&old, saves.join(Slot::Autosave.file_name())));
    if let Err(error) = moved {
        bevy::log::warn!("Could not move the old save into the autosave: {error}");
    }
}

const SAVES: &str = "saves";

fn folder() -> io::Result<std::path::PathBuf> {
    Ok(data_folder()?.join(SAVES))
}

/// The game's data folder: in `$XDG_DATA_HOME` (or `~/.local/share`) on
/// Linux, `%APPDATA%` on Windows and `~/Library/Application Support` on macOS.
#[cfg(all(not(test), not(target_arch = "wasm32")))]
fn data_folder() -> io::Result<std::path::PathBuf> {
    use std::path::PathBuf;

    let var = |name| std::env::var_os(name).map(PathBuf::from);
    let data = if cfg!(target_os = "windows") {
        var("APPDATA")
    } else if cfg!(target_os = "macos") {
        var("HOME").map(|home| home.join("Library/Application Support"))
    } else {
        var("XDG_DATA_HOME")
            .filter(|path| path.is_absolute())
            .or_else(|| var("HOME").map(|home| home.join(".local/share")))
    };
    data.map(|dir| dir.join("roadside-picnic"))
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no data folder"))
}

/// Tests never read or write the player's saves: a folder of their own,
/// which none of them writes through the public calls.
#[cfg(all(test, not(target_arch = "wasm32")))]
fn data_folder() -> io::Result<std::path::PathBuf> {
    Ok(std::env::temp_dir().join(format!("rp-test-data-{}", std::process::id())))
}

// The web build keeps no saves.
#[cfg(target_arch = "wasm32")]
fn data_folder() -> io::Result<std::path::PathBuf> {
    Err(io::ErrorKind::Unsupported.into())
}

#[cfg(target_arch = "wasm32")]
fn list_in(_: &std::path::Path) -> Vec<SlotInfo> {
    Vec::new()
}

#[cfg(target_arch = "wasm32")]
fn write_in(_: &std::path::Path, _: Slot, _: &Progress) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

#[cfg(target_arch = "wasm32")]
fn delete_in(_: &std::path::Path, _: Slot) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

#[cfg(target_arch = "wasm32")]
fn migrate_in(_: &std::path::Path) {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::save::progress::sample;

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("rp-saves-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn saved_at(at: u64) -> Progress {
        Progress {
            saved_at: at,
            ..sample()
        }
    }

    #[test]
    fn slots_list_newest_first_and_damaged_last() {
        let dir = scratch("list");
        write_in(&dir, Slot::Player(2), &saved_at(10)).expect("written");
        write_in(&dir, Slot::Autosave, &saved_at(30)).expect("written");
        write_in(&dir, Slot::Player(1), &saved_at(20)).expect("written");
        std::fs::write(dir.join("save-3.txt"), "garbage").expect("written");
        let listed: Vec<(Slot, Option<u64>)> = list_in(&dir)
            .into_iter()
            .map(|info| (info.slot, info.progress.map(|p| p.saved_at)))
            .collect();
        assert_eq!(
            listed,
            [
                (Slot::Autosave, Some(30)),
                (Slot::Player(1), Some(20)),
                (Slot::Player(2), Some(10)),
                (Slot::Player(3), None),
            ]
        );
        assert_eq!(read_in(&dir, Slot::Player(1)).ok(), Some(saved_at(20)));
        assert!(read_in(&dir, Slot::Player(3)).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn files_the_game_cannot_read_are_listed_unreadable() {
        let dir = scratch("unreadable");
        write_in(&dir, Slot::Player(1), &saved_at(10)).expect("written");
        // Not UTF-8, and a folder where a file should be: neither reads.
        std::fs::write(dir.join("save-4.txt"), [0xff, 0xfe, 0x00]).expect("written");
        std::fs::create_dir(dir.join("save-5.txt")).expect("made");
        let listed: Vec<(Slot, bool)> = list_in(&dir)
            .into_iter()
            .map(|info| (info.slot, info.progress.is_some()))
            .collect();
        assert_eq!(
            listed,
            [
                (Slot::Player(1), true),
                (Slot::Player(4), false),
                (Slot::Player(5), false),
            ]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_v1_save_is_dated_by_its_file() {
        use std::time::{Duration, UNIX_EPOCH};

        let dir = scratch("v1-date");
        std::fs::create_dir_all(&dir).expect("made");
        let v1 =
            "roadside-picnic progress 1\nhours 9\nstalker 1 2 3\ncar 4 5 6 0.5\nsurveyed 0101\n";
        let path = dir.join(Slot::Player(1).file_name());
        std::fs::write(&path, v1).expect("written");
        write_in(&dir, Slot::Player(2), &saved_at(1_600_000_000)).expect("written");
        let set_modified = |path: &Path, at: u64| {
            std::fs::File::options()
                .write(true)
                .open(path)
                .and_then(|file| file.set_modified(UNIX_EPOCH + Duration::from_secs(at)))
                .expect("dated");
        };
        set_modified(&path, 1_700_000_000);
        // A v2 save keeps the date written in it, whatever its file says.
        set_modified(&dir.join(Slot::Player(2).file_name()), 1_800_000_000);
        let listed: Vec<(Slot, Option<u64>)> = list_in(&dir)
            .into_iter()
            .map(|info| (info.slot, info.progress.map(|p| p.saved_at)))
            .collect();
        assert_eq!(
            listed,
            [
                (Slot::Player(1), Some(1_700_000_000)),
                (Slot::Player(2), Some(1_600_000_000)),
            ]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn deleting_a_slot_removes_only_its_file() {
        let dir = scratch("delete");
        write_in(&dir, Slot::Player(1), &saved_at(1)).expect("written");
        write_in(&dir, Slot::Player(2), &saved_at(2)).expect("written");
        delete_in(&dir, Slot::Player(1)).expect("deleted");
        let left: Vec<Slot> = list_in(&dir).into_iter().map(|info| info.slot).collect();
        assert_eq!(left, [Slot::Player(2)]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_old_progress_file_becomes_the_autosave() {
        let data = scratch("migrate");
        std::fs::create_dir_all(&data).expect("made");
        std::fs::write(data.join("progress.txt"), saved_at(0).to_text()).expect("written");
        migrate_in(&data);
        let saves = data.join("saves");
        assert!(!data.join("progress.txt").exists());
        assert_eq!(read_in(&saves, Slot::Autosave).ok(), Some(saved_at(0)));
        // With an autosave already there, a stray old file is left alone.
        std::fs::write(data.join("progress.txt"), "old").expect("written");
        migrate_in(&data);
        assert!(data.join("progress.txt").exists());
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn a_failed_write_reports_an_error() {
        let dir = scratch("blocked");
        std::fs::create_dir_all(dir.parent().expect("a parent")).expect("made");
        std::fs::write(&dir, "a file, not a folder").expect("written");
        assert!(write_in(&dir, Slot::Autosave, &sample()).is_err());
        let _ = std::fs::remove_file(&dir);
    }

    #[test]
    fn tests_keep_out_of_the_players_saves() {
        let folder = folder().expect("a folder");
        assert!(folder.starts_with(std::env::temp_dir()), "{folder:?}");
    }

    #[test]
    fn slot_files_are_named_for_their_slot() {
        assert_eq!(Slot::Autosave.file_name(), "autosave.txt");
        assert_eq!(Slot::Player(PLAYER_SLOTS).file_name(), "save-6.txt");
    }
}
