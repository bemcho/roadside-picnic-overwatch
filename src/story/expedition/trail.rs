//! Red's trail on the walk: where Red's body went, and in what gait, one
//! point every half metre. Arthur walks it in order, keeping ten metres of it
//! between himself and Red; he does no pathfinding of his own, since the
//! trail is where Red's body could go.

use std::collections::VecDeque;

use bevy::prelude::*;

use crate::player::Gait;

/// Metres between the trail's points.
pub(crate) const STEP: f32 = 0.5;
/// How much trail Arthur keeps between himself and Red, in metres.
pub(crate) const FOLLOW_GAP: f32 = 10.0;

/// Red's trail ahead of Arthur, oldest point first.
#[derive(Resource, Default, Debug)]
pub(crate) struct Trail {
    points: VecDeque<(Vec2, Gait)>,
}

impl Trail {
    /// Adds where Red is, once Red is a step past the last point.
    pub(crate) fn record(&mut self, at: Vec2, gait: Gait) {
        if self
            .points
            .back()
            .is_none_or(|&(last, _)| last.distance(at) >= STEP)
        {
            self.points.push_back((at, gait));
        }
    }

    /// The trail's length from its first point to its last, in metres.
    pub(crate) fn length(&self) -> f32 {
        self.points
            .iter()
            .zip(self.points.iter().skip(1))
            .map(|((a, _), (b, _))| a.distance(*b))
            .sum()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.points.is_empty()
    }

    /// How many points are left.
    pub(crate) fn len(&self) -> usize {
        self.points.len()
    }

    /// The gait of the point Arthur heads for next.
    pub(crate) fn gait_ahead(&self) -> Option<Gait> {
        self.points.front().map(|&(_, gait)| gait)
    }

    /// The points still ahead of Arthur, for the line that shows them.
    pub(crate) fn points(&self) -> impl Iterator<Item = Vec2> + '_ {
        self.points.iter().map(|&(at, _)| at)
    }

    /// Arthur's next spot from `from`: on along the trail at most `max`
    /// metres, keeping `gap` metres of it ahead of him, and the gait Red had
    /// there; `None` when he has caught up. The points he passes are spent.
    pub(crate) fn take_step(&mut self, from: Vec2, gap: f32, max: f32) -> Option<(Vec2, Gait)> {
        let &(first, mut gait) = self.points.front()?;
        let ahead = from.distance(first) + self.length();
        if ahead <= gap {
            return None;
        }
        let mut budget = max.min(ahead - gap);
        let mut at = from;
        while let Some(&(next, next_gait)) = self.points.front() {
            gait = next_gait;
            let left = at.distance(next);
            if left > budget {
                at = at.move_towards(next, budget);
                break;
            }
            at = next;
            budget -= left;
            self.points.pop_front();
        }
        Some((at, gait))
    }

    /// Forgets the trail: the next one starts from wherever Arthur stands.
    pub(crate) fn cut(&mut self) {
        self.points.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Red's walk from `from` to `to` in `gait`, recorded every 10 cm.
    fn walk(trail: &mut Trail, from: Vec2, to: Vec2, gait: Gait) {
        let steps = (from.distance(to) / 0.1).ceil() as usize;
        for i in 0..=steps {
            trail.record(from.lerp(to, i as f32 / steps as f32), gait);
        }
    }

    /// Arthur's steps from `from` until he stops, at most `max` metres each.
    fn follow(trail: &mut Trail, mut from: Vec2, max: f32) -> (Vec2, Vec<Gait>) {
        let mut gaits = Vec::new();
        while let Some((at, gait)) = trail.take_step(from, FOLLOW_GAP, max) {
            from = at;
            gaits.push(gait);
        }
        (from, gaits)
    }

    #[test]
    fn the_trail_keeps_ten_metres_between_them() {
        let mut trail = Trail::default();
        walk(&mut trail, Vec2::ZERO, Vec2::new(30.0, 0.0), Gait::Walk);
        assert!((trail.length() - 30.0).abs() < STEP, "{}", trail.length());
        let (arthur, _) = follow(&mut trail, Vec2::ZERO, 0.05);
        assert!(
            (arthur.x - 20.0).abs() < 0.1 && arthur.y.abs() < 1e-4,
            "Arthur stops at {arthur}"
        );
    }

    #[test]
    fn arthur_takes_the_gait_red_had_there() {
        let mut trail = Trail::default();
        walk(&mut trail, Vec2::ZERO, Vec2::new(5.0, 0.0), Gait::Walk);
        walk(
            &mut trail,
            Vec2::new(5.0, 0.0),
            Vec2::new(30.0, 0.0),
            Gait::Crawl,
        );
        let (_, gaits) = follow(&mut trail, Vec2::ZERO, 0.05);
        assert_eq!(gaits.first(), Some(&Gait::Walk));
        assert_eq!(gaits.last(), Some(&Gait::Crawl));
    }

    #[test]
    fn he_stops_when_he_catches_up() {
        let mut trail = Trail::default();
        walk(&mut trail, Vec2::ZERO, Vec2::new(8.0, 0.0), Gait::Run);
        assert_eq!(trail.take_step(Vec2::ZERO, FOLLOW_GAP, 1.0), None);
        // Each step goes no farther than it may.
        walk(
            &mut trail,
            Vec2::new(8.0, 0.0),
            Vec2::new(30.0, 0.0),
            Gait::Run,
        );
        let (at, _) = trail
            .take_step(Vec2::ZERO, FOLLOW_GAP, 0.3)
            .expect("Red is 30 m on");
        assert!((at.length() - 0.3).abs() < 1e-4, "{at}");
    }

    #[test]
    fn a_cut_trail_starts_again_from_him() {
        let mut trail = Trail::default();
        walk(&mut trail, Vec2::ZERO, Vec2::new(30.0, 0.0), Gait::Walk);
        let arthur = Vec2::new(2.0, 0.0);
        trail.cut();
        assert_eq!(trail.length(), 0.0);
        walk(
            &mut trail,
            Vec2::new(2.0, 1.0),
            Vec2::new(2.0, 30.0),
            Gait::Walk,
        );
        let (at, _) = follow(&mut trail, arthur, 0.05);
        assert!(
            (at.x - 2.0).abs() < 1e-3,
            "not back along the old trail: {at}"
        );
        assert!(at.y > 15.0, "up the new one: {at}");
    }
}
