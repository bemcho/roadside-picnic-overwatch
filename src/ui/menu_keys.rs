//! The keys Roadside's own dialogs share, as `gt_settings`' screen reads them:
//! arrows move, Enter confirms, Esc goes back, Tab and Shift+Tab switch, Del
//! deletes. Each dialog polls `ButtonInput` and takes what it needs; the mouse
//! is each dialog's own. The map keeps its own keys.

use bevy::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum MenuKey {
    Up,
    Down,
    Left,
    Right,
    Next,
    Previous,
    Confirm,
    Back,
    Delete,
}

/// This frame's new presses, in this order: the arrows, Tab (`Previous` while
/// either Shift is held, else `Next`), Enter or `NumpadEnter`, Escape, Delete.
pub(super) fn menu_keys(keys: &ButtonInput<KeyCode>) -> Vec<MenuKey> {
    let tab = if keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]) {
        MenuKey::Previous
    } else {
        MenuKey::Next
    };
    [
        (KeyCode::ArrowUp, MenuKey::Up),
        (KeyCode::ArrowDown, MenuKey::Down),
        (KeyCode::ArrowLeft, MenuKey::Left),
        (KeyCode::ArrowRight, MenuKey::Right),
        (KeyCode::Tab, tab),
        (KeyCode::Enter, MenuKey::Confirm),
        (KeyCode::NumpadEnter, MenuKey::Confirm),
        (KeyCode::Escape, MenuKey::Back),
        (KeyCode::Delete, MenuKey::Delete),
    ]
    .into_iter()
    .filter(|&(key, _)| keys.just_pressed(key))
    .map(|(_, meaning)| meaning)
    .collect()
}

/// One step from `at` among `count`, wrapping both ways; 0 when `count` is 0.
/// An `at` past the end counts as the last.
pub(super) fn step(at: usize, count: usize, forward: bool) -> usize {
    if count == 0 {
        return 0;
    }
    let by = if forward { 1 } else { count - 1 };
    (at.min(count - 1) + by) % count
}

/// The background of the row or button under a dialog's cursor.
pub(super) const LIT_BACKGROUND: Color = Color::srgba(0.61, 0.48, 0.27, 0.35);

/// Leaves the game. The log says where from, so a walk can tell a quit by the
/// keys from its own F12.
pub(super) fn quit(from: &str, exits: &mut MessageWriter<AppExit>) {
    info!("Quit: chosen in {from}");
    exits.write(AppExit::Success);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pressed(codes: &[KeyCode]) -> ButtonInput<KeyCode> {
        let mut keys = ButtonInput::default();
        for &code in codes {
            keys.press(code);
        }
        keys
    }

    #[test]
    fn each_key_maps_as_the_settings_screen_reads_it() {
        for (code, meaning) in [
            (KeyCode::ArrowUp, MenuKey::Up),
            (KeyCode::ArrowDown, MenuKey::Down),
            (KeyCode::ArrowLeft, MenuKey::Left),
            (KeyCode::ArrowRight, MenuKey::Right),
            (KeyCode::Tab, MenuKey::Next),
            (KeyCode::Enter, MenuKey::Confirm),
            (KeyCode::NumpadEnter, MenuKey::Confirm),
            (KeyCode::Escape, MenuKey::Back),
            (KeyCode::Delete, MenuKey::Delete),
        ] {
            assert_eq!(menu_keys(&pressed(&[code])), [meaning], "{code:?}");
        }
        assert!(menu_keys(&pressed(&[KeyCode::Space])).is_empty());
    }

    #[test]
    fn shift_tab_goes_back() {
        for shift in [KeyCode::ShiftLeft, KeyCode::ShiftRight] {
            let keys = pressed(&[shift, KeyCode::Tab]);
            assert_eq!(menu_keys(&keys), [MenuKey::Previous], "{shift:?}");
        }
    }

    #[test]
    fn a_held_key_is_not_pressed_again() {
        let mut keys = pressed(&[KeyCode::ArrowDown]);
        keys.clear();
        assert!(keys.pressed(KeyCode::ArrowDown));
        assert!(menu_keys(&keys).is_empty());
    }

    #[test]
    fn step_wraps_both_ways_and_survives_an_empty_list() {
        assert_eq!(step(0, 4, false), 3);
        assert_eq!(step(3, 4, true), 0);
        assert_eq!(step(1, 4, true), 2);
        assert_eq!(step(0, 0, true), 0);
        // A list that shrank under the cursor steps from its new end.
        assert_eq!(step(5, 3, false), 1);
    }
}
