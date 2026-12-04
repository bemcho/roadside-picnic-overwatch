//! Swept contact against a moving posed pillar. The fixture moves in a
//! straight line without steering, so its pillar axes translate linearly.
use bevy::prelude::*;

use crate::world::Pillar;

#[derive(Clone, Copy, Debug)]
pub(super) struct Hit {
    pub point: Vec3,
    pub velocity: Vec3,
    pub fraction: f32,
}

/// Sweep the actor's horizontal capsule against a translating cylinder.
/// Both positions represent the actor's feet. A contact enters the true
/// horizontal swept disc and overlaps the vertical interval at that time.
pub(super) fn sweep(
    old_body: Vec3,
    body: Vec3,
    body_velocity: Vec3,
    old: Pillar,
    new: Pillar,
    dt: f32,
) -> Option<Hit> {
    let radius = old.radius.max(new.radius) + 0.30;
    let start = old_body.xz() - old.xz();
    let end = body.xz() - new.xz();
    let delta = end - start;
    let a = delta.length_squared();
    if a <= 1e-10 || dt <= 0.0 {
        return None;
    }
    let b = start.dot(delta);
    let c = start.length_squared() - radius * radius;
    // An already-overlapping pair must exit before it can trigger another hit.
    if c <= 0.0 || b >= 0.0 {
        return None;
    }
    let disc = b * b - a * c;
    if disc <= 0.0 {
        return None;
    }
    let t = (-b - disc.sqrt()) / a;
    if !(0.0..=1.0).contains(&t) {
        return None;
    }
    let feet = old_body.lerp(body, t);
    let bottom = old.bottom.lerp(new.bottom, t);
    let top = old.top.lerp(new.top, t);
    if feet.y + 1.75 < bottom || feet.y > top {
        return None;
    }
    let outward = (start + delta * t).normalize_or_zero();
    // Position samples can straddle an entire render Update; several fixed
    // ticks may consume that same Update. Use accepted controller velocity
    // for severity rather than dividing render displacement by fixed delta.
    let car_velocity = (new.xz() - old.xz()) / dt;
    let closing = (car_velocity - body_velocity.xz()).dot(outward);
    // Light touches don't take the controlled actor's balance.
    if closing < 3.0 {
        return None;
    }
    let point = feet - Vec3::new(outward.x, 0.0, outward.y) * 0.30;
    Some(Hit {
        fraction: t,
        point: point.with_y((feet.y + 0.8).clamp(bottom, top)),
        // Direction/severity evidence for the replay log; the kinematic
        // proxy supplies the real impulse, not a second scripted shove.
        velocity: Vec3::new(outward.x, 0.0, outward.y) * (closing * 0.35).min(4.5),
    })
}

/// A short visual brace predicts the same relative hard contact as the
/// authority sweep. It neither activates physics nor changes input.
pub(super) fn anticipation(
    feet: Vec3,
    body_velocity: Vec3,
    pillar: Pillar,
    car_velocity: Vec2,
) -> f32 {
    const LEAD_SECONDS: f32 = 0.28;
    let offset = car_velocity * LEAD_SECONDS;
    let future = Pillar {
        x: pillar.x + offset.x,
        z: pillar.z + offset.y,
        ..pillar
    };
    sweep(
        feet,
        feet + body_velocity * LEAD_SECONDS,
        body_velocity,
        pillar,
        future,
        LEAD_SECONDS,
    )
    .map_or(0.0, |hit| (1.0 - hit.fraction).clamp(0.0, 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn car(x: f32, z: f32) -> Pillar {
        Pillar {
            x,
            z,
            radius: 0.8,
            bottom: 0.0,
            top: 1.8,
        }
    }

    #[test]
    fn avatar_impact_brace_predicts_only_a_hard_closing_contact() {
        assert!(anticipation(Vec3::ZERO, Vec3::ZERO, car(2.0, 0.0), -Vec2::X * 8.0) > 0.0);
        assert_eq!(
            anticipation(Vec3::ZERO, Vec3::ZERO, car(2.0, 3.0), -Vec2::X * 8.0),
            0.0
        );
        assert_eq!(
            anticipation(Vec3::ZERO, Vec3::ZERO, car(2.0, 0.0), Vec2::X * 8.0),
            0.0
        );
        assert_eq!(
            anticipation(Vec3::ZERO, Vec3::ZERO, car(1.2, 0.0), -Vec2::X),
            0.0
        );
    }

    #[test]
    fn avatar_impact_fast_crossing_is_directional() {
        let hit = sweep(
            Vec3::ZERO,
            Vec3::ZERO,
            Vec3::ZERO,
            car(-4.0, 0.0),
            car(4.0, 0.0),
            0.2,
        )
        .expect("must not tunnel");
        assert!(hit.velocity.x > 0.0);
        assert!(hit.velocity.z.abs() < 0.001);
    }

    #[test]
    fn avatar_impact_near_miss_and_separation_are_not_knockdown() {
        let origin = Vec3::ZERO;
        for (old, new) in [
            (car(-4.0, 1.2), car(4.0, 1.2)),
            (car(-1.0, 0.0), car(-4.0, 0.0)),
        ] {
            assert!(sweep(origin, origin, Vec3::ZERO, old, new, 0.2).is_none());
        }
    }

    #[test]
    fn avatar_impact_render_sample_does_not_inflate_fixed_tick_severity() {
        let stationary = car(0.0, 0.0);
        assert!(
            sweep(
                Vec3::new(-1.2, 0.0, 0.0),
                Vec3::new(-1.0, 0.0, 0.0),
                Vec3::new(0.5, 0.0, 0.0),
                stationary,
                stationary,
                1.0 / 120.0,
            )
            .is_none()
        );
    }

    #[test]
    fn avatar_impact_weak_touch_and_high_clearance_do_not_knock_down() {
        let origin = Vec3::ZERO;
        assert!(
            sweep(
                origin,
                origin,
                Vec3::ZERO,
                car(-2.0, 0.0),
                car(-1.0, 0.0),
                1.0
            )
            .is_none()
        );
        let above = Vec3::Y * 3.0;
        assert!(sweep(above, above, Vec3::ZERO, car(-4.0, 0.0), car(4.0, 0.0), 0.2).is_none());
    }
}
