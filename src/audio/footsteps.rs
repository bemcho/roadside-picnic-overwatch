//! Which stock `gt_synth` surface each [`Footing`] sounds as. The steps are
//! synthesized by `gt_synth::footstep`.

use gt_synth::Surface;

use crate::world::Footing;

/// The surface a step on `footing` sounds as.
pub(super) fn surface(footing: Footing) -> Surface {
    match footing {
        Footing::Weeds => Surface::WEEDS,
        Footing::Earth => Surface::EARTH,
        Footing::Mud => Surface::MUD,
        Footing::Gravel => Surface::GRAVEL,
        Footing::Asphalt => Surface::ASPHALT,
        Footing::Rock => Surface::ROCK,
        Footing::SteppingStones => Surface::STEPPING_STONES,
        Footing::Metal => Surface::METAL,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_footing_has_its_stock_surface() {
        // The surfaces are salted 1 to 8 in `Footing::ALL`'s order, so this
        // keeps each footing's seed what it was before the swap.
        assert_eq!(Footing::ALL.map(surface), Surface::ALL);
    }
}
