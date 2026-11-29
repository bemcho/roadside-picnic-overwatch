//! Lamps for the dark: the stalker's head lamp and the galosh's bow lamp,
//! lit once the daylight goes (`WorldClock::daylight`). The head lamp shines
//! wherever the stalker faces, on foot or on the galosh's open deck (inside
//! the car it is hidden with them); the galosh's only while someone flies it
//! or its course recorder brings it home.

use bevy::prelude::*;

use super::Player;
use super::vehicle::{Driving, Galosh};
use crate::world::WorldClock;

/// Below this daylight the lamps come on.
const DUSK: f32 = 0.3;
const LAMP_COLOR: Color = Color::srgb(1.0, 0.95, 0.86);

/// Which lamp it is, and so when it shines.
#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum NightLamp {
    Head,
    Bow,
}

/// The head lamp, at brow height a little ahead of the face, looking down
/// the way the stalker faces (+Z) to the ground a few meters on.
pub(super) fn head_lamp() -> impl Bundle {
    (
        NightLamp::Head,
        SpotLight {
            color: LAMP_COLOR,
            intensity: 2.0e6,
            range: 28.0,
            radius: 0.03,
            inner_angle: 0.25,
            outer_angle: 0.55,
            shadow_maps_enabled: true,
            ..default()
        },
        Visibility::Hidden,
        Transform::from_xyz(0.0, 1.72, 0.18).looking_to(Vec3::Z - Vec3::Y * 0.3, Vec3::Y),
    )
}

/// The galosh's searchlight, over the bow (+Z), throwing a long spot ahead.
pub(super) fn bow_lamp(deck: f32, bow: f32) -> impl Bundle {
    (
        NightLamp::Bow,
        SpotLight {
            color: LAMP_COLOR,
            intensity: 4.0e7,
            range: 90.0,
            radius: 0.15,
            inner_angle: 0.18,
            outer_angle: 0.42,
            shadow_maps_enabled: true,
            ..default()
        },
        Visibility::Hidden,
        Transform::from_xyz(0.0, deck + 0.7, bow).looking_to(Vec3::Z - Vec3::Y * 0.12, Vec3::Y),
    )
}

/// Whether `lamp` shines: only in the dark, and the bow lamp only while the
/// galosh is flown or flies itself home.
fn shines(lamp: NightLamp, dark: bool, flown: bool) -> bool {
    dark && (lamp == NightLamp::Head || flown)
}

pub(super) fn light_night_lamps(
    clock: Res<WorldClock>,
    driver: Query<&Driving, With<Player>>,
    galoshes: Query<&Galosh>,
    mut lamps: Query<(&NightLamp, &ChildOf, &mut Visibility)>,
) {
    let dark = clock.daylight() < DUSK;
    let driven = driver.single().ok().map(|driving| driving.0);
    for (&lamp, parent, mut visibility) in &mut lamps {
        let owner = parent.parent();
        let flown = Some(owner) == driven || galoshes.get(owner).is_ok_and(Galosh::homing);
        visibility.set_if_neq(if shines(lamp, dark, flown) {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lamps_shine_only_in_the_dark_and_the_bow_lamp_only_in_flight() {
        assert!(shines(NightLamp::Head, true, false));
        assert!(!shines(NightLamp::Head, false, false));
        assert!(!shines(NightLamp::Bow, true, false));
        assert!(shines(NightLamp::Bow, true, true));
        assert!(!shines(NightLamp::Bow, false, true));
    }
}
