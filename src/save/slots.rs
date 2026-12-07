//! The seven save slots as the menus see them: `gt_save` keeps the files
//! (the autosave and the player's six in the `saves` folder, written
//! atomically); this decodes them, dates a v1 save by its file and moves the
//! single save from before the slots into the autosave.

#[cfg(not(target_arch = "wasm32"))]
use std::path::Path;
use std::time::SystemTime;

use gt_save::{SaveSlots, Slot, SlotEntry};

use super::progress::Progress;

/// The game's folder name in the platform's data folder.
pub(crate) const GAME_ID: &str = "roadside-picnic";

/// How many slots the player saves into by hand.
pub(crate) const PLAYER_SLOTS: u8 = 6;

/// A slot with a file; `progress` is `None` when the game can't read it
/// (damaged, not UTF-8, no permission).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SlotInfo {
    pub slot: Slot,
    pub progress: Option<Progress>,
}

/// The slots that hold a file, newest saved first (by the date written in
/// the save, not the file's) and unreadable ones last; ties keep the slot
/// order, the autosave first.
pub(crate) fn list(slots: &SaveSlots) -> Vec<SlotInfo> {
    let mut listed: Vec<SlotInfo> = slots.list().into_iter().map(decoded).collect();
    listed.sort_by_key(|info| {
        let saved_at = info.progress.as_ref().map(|progress| progress.saved_at);
        (std::cmp::Reverse(saved_at), rank(info.slot))
    });
    listed
}

/// The most recently saved progress, from whichever slot holds it.
pub(crate) fn newest(slots: &SaveSlots) -> Option<Progress> {
    list(slots).into_iter().find_map(|info| info.progress)
}

/// The slot's place in the menus: the autosave, then Save 1 to 6.
fn rank(slot: Slot) -> u8 {
    match slot {
        Slot::Autosave => 0,
        Slot::Player(number) => number,
    }
}

fn decoded(entry: SlotEntry) -> SlotInfo {
    let progress = entry
        .text
        .as_deref()
        .and_then(Progress::from_text)
        .map(|progress| dated(progress, entry.modified));
    SlotInfo {
        slot: entry.slot,
        progress,
    }
}

/// A v1 save holds no date: its file's modification time stands in, for
/// the lists to show and sort by.
fn dated(progress: Progress, modified: Option<SystemTime>) -> Progress {
    if progress.saved_at != 0 {
        return progress;
    }
    let modified = modified
        .and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |since| since.as_secs());
    Progress {
        saved_at: modified,
        ..progress
    }
}

/// Moves the single save from before the slots into the autosave. Run in
/// `Startup`, before `gt_save` first reads or writes a slot (its systems run
/// from the first `PreUpdate` on, the menus later still).
pub(crate) fn migrate() {
    #[cfg(not(target_arch = "wasm32"))]
    if let Ok(data) = gt_save::data_folder(GAME_ID) {
        migrate_in(&data);
    }
}

/// `data` is the game's own data folder, which holds `saves/`.
#[cfg(not(target_arch = "wasm32"))]
fn migrate_in(data: &Path) {
    let old = data.join("progress.txt");
    // Must match the folder `gt_save`'s `SaveStore::for_game` joins.
    let saves = data.join("saves");
    if !old.exists() || saves.join(Slot::Autosave.file_name()).exists() {
        return;
    }
    let moved = std::fs::create_dir_all(&saves)
        .and_then(|()| std::fs::rename(&old, saves.join(Slot::Autosave.file_name())));
    if let Err(error) = moved {
        bevy::log::warn!("Could not move the old save into the autosave: {error}");
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use std::path::PathBuf;
    use std::time::{Duration, UNIX_EPOCH};

    use gt_save::SaveStore;

    use super::*;
    use crate::save::progress::sample;

    /// A folder of the test's own, removed when the test ends.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("rp-saves-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).expect("made");
            Self(dir)
        }

        fn slots(&self) -> SaveSlots {
            SaveSlots::new(SaveStore::new(&self.0, PLAYER_SLOTS))
        }

        fn put(&self, slot: Slot, text: &str, modified: u64) {
            let path = self.0.join(slot.file_name());
            std::fs::write(&path, text).expect("written");
            std::fs::File::options()
                .write(true)
                .open(&path)
                .and_then(|file| file.set_modified(UNIX_EPOCH + Duration::from_secs(modified)))
                .expect("dated");
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn saved_at(at: u64) -> Progress {
        Progress {
            saved_at: at,
            ..sample()
        }
    }

    fn listed(slots: &SaveSlots) -> Vec<(Slot, Option<u64>)> {
        list(slots)
            .into_iter()
            .map(|info| (info.slot, info.progress.map(|p| p.saved_at)))
            .collect()
    }

    #[test]
    fn the_lists_sort_by_the_date_saved_not_the_files() {
        let scratch = Scratch::new("list");
        // The files' times run against the dates written in the saves.
        scratch.put(Slot::Player(2), &saved_at(10).to_text(), 300);
        scratch.put(Slot::Autosave, &saved_at(30).to_text(), 100);
        scratch.put(Slot::Player(1), &saved_at(20).to_text(), 200);
        // Saved the same second: the autosave first, as the menus had it.
        scratch.put(Slot::Player(4), &saved_at(30).to_text(), 400);
        scratch.put(Slot::Player(3), "garbage", 500);
        assert_eq!(
            listed(&scratch.slots()),
            [
                (Slot::Autosave, Some(30)),
                (Slot::Player(4), Some(30)),
                (Slot::Player(1), Some(20)),
                (Slot::Player(2), Some(10)),
                (Slot::Player(3), None),
            ]
        );
        assert_eq!(newest(&scratch.slots()), Some(saved_at(30)));
    }

    #[test]
    fn a_v1_save_is_dated_by_its_file() {
        let scratch = Scratch::new("v1-date");
        let v1 =
            "roadside-picnic progress 1\nhours 9\nstalker 1 2 3\ncar 4 5 6 0.5\nsurveyed 0101\n";
        scratch.put(Slot::Player(1), v1, 1_700_000_000);
        // A v2 save keeps the date written in it, whatever its file says.
        scratch.put(
            Slot::Player(2),
            &saved_at(1_600_000_000).to_text(),
            1_800_000_000,
        );
        assert_eq!(
            listed(&scratch.slots()),
            [
                (Slot::Player(1), Some(1_700_000_000)),
                (Slot::Player(2), Some(1_600_000_000)),
            ]
        );
    }

    #[test]
    fn the_old_progress_file_becomes_the_autosave() {
        let scratch = Scratch::new("migrate");
        let data = &scratch.0;
        std::fs::write(data.join("progress.txt"), saved_at(0).to_text()).expect("written");
        migrate_in(data);
        assert!(!data.join("progress.txt").exists());
        let saves = SaveSlots::new(SaveStore::new(data.join("saves"), PLAYER_SLOTS));
        let autosave = list(&saves)
            .into_iter()
            .find(|info| info.slot == Slot::Autosave)
            .and_then(|info| info.progress)
            .expect("the old save is the autosave");
        assert_eq!(
            Progress {
                saved_at: 0,
                ..autosave
            },
            saved_at(0)
        );
        // With an autosave already there, a stray old file is left alone.
        std::fs::write(data.join("progress.txt"), "old").expect("written");
        migrate_in(data);
        assert!(data.join("progress.txt").exists());
    }

    /// The saves stay where they were: `gt_save`'s folder for the game is
    /// the one Roadside kept, `roadside-picnic` in `$XDG_DATA_HOME` (an
    /// absolute one) or `~/.local/share`; `SaveStore::for_game` adds
    /// `saves/` (gt_save's own test). Windows and macOS share the rule's
    /// other two arms, which `gt_save::data_folder` keeps word for word.
    #[test]
    #[cfg(all(unix, not(target_os = "macos")))]
    fn the_save_folder_is_where_roadside_kept_it() {
        let var = |name| std::env::var_os(name).map(PathBuf::from);
        let expected = var("XDG_DATA_HOME")
            .filter(|path| path.is_absolute())
            .or_else(|| var("HOME").map(|home| home.join(".local/share")))
            .map(|data| data.join("roadside-picnic"));
        assert_eq!(gt_save::data_folder(GAME_ID).ok(), expected);
    }
}
