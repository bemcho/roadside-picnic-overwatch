//! What a Mutt makes of the anomalies (`zone::senses`): inside an anomaly's
//! whine radius it whines every 2 to 4 s and slows to a walk, it keeps out of
//! the smaller keep-out radius unless a chase lures it in, and it bolts with
//! a yelp from anything going off within `FRIGHT` meters.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

use crate::world::terrain::lattice_hash;
use crate::zone::AnomalyDischarged;
use crate::zone::field::footprint_offset;
use crate::zone::footprint::Footprint;
use crate::zone::senses::{Senses, mutt_sense};

/// How near an anomaly going off sends a Mutt bolting, in meters.
pub(super) const FRIGHT: f32 = 40.0;
/// Seconds a Mutt bolts for.
pub(super) const BOLT: f32 = 4.0;
/// The widest whine radius (a grinder's), and a stride more.
const WHINE_REACH: f32 = 16.0;

/// An anomaly's keep-out, in coordinates relative to the creature.
/// Keep the actual outline and pole segment, not a circular approximation.
#[derive(Clone, Copy, Debug)]
pub(super) struct Fence {
    center: Vec3,
    link: Option<Vec2>,
    footprint: Footprint,
    keep: f32,
}

impl Fence {
    /// How deep inside the keep-out a step of `delta` lands (below 0: out).
    fn depth(&self, delta: Vec2) -> f32 {
        let (offset, _) = footprint_offset(self.center, self.link, delta.extend(0.0).xzy());
        self.keep - self.footprint.edge(offset)
    }
}

/// Whether a step of `delta` lands deeper inside a keep-out than the Mutt
/// stands now: one already inside may step out or along, never in.
pub(super) fn deeper(fences: &[Fence], delta: Vec2) -> bool {
    fences.iter().any(|fence| {
        let after = fence.depth(delta);
        after > 0.0 && after > fence.depth(Vec2::ZERO) + 1e-4
    })
}

/// What a Mutt senses of the anomalies around it.
#[derive(Default)]
pub(super) struct Wariness {
    pub whining: bool,
    pub fences: Vec<Fence>,
}

/// What the Mutts read of the Zone: the anomalies near them, and those
/// going off.
#[derive(SystemParam)]
pub(in crate::world) struct MuttSenses<'w, 's> {
    senses: Senses<'w, 's>,
    discharges: MessageReader<'w, 's, AnomalyDischarged>,
}

impl MuttSenses<'_, '_> {
    /// Where anomalies went off since the Mutts last looked.
    pub(super) fn blasts(&mut self) -> Vec<Vec2> {
        self.discharges.read().map(|blast| blast.at.xz()).collect()
    }

    /// What a Mutt standing at `at` senses.
    pub(super) fn sense(&self, at: Vec3) -> Wariness {
        wariness(&self.senses, at)
    }
}

impl Wariness {
    pub(super) fn clear(&self) -> bool {
        self.fences
            .iter()
            .all(|fence| fence.depth(Vec2::ZERO) <= 0.0)
    }
}

/// The same live keep-out for Mutts and marching machines.
pub(super) fn wariness(senses: &Senses, at: Vec3) -> Wariness {
    let mut wary = Wariness::default();
    for near in senses.around(at, WHINE_REACH) {
        let Some(sense) = mutt_sense(near.hit.kind, near.stir) else {
            continue;
        };
        wary.whining |= near.hit.across < sense.whine;
        if let Some((center, link, footprint)) = senses.field().geometry(near.hit.entity) {
            wary.fences.push(Fence {
                center: center - at,
                link: link.map(|partner| partner - at.xz()),
                footprint,
                keep: sense.keep_out,
            });
        }
    }
    wary
}

/// Seconds from a Mutt's `count`th whine to its next: 2 to 4, by its home.
pub(super) fn whine_gap(home: Vec2, count: u32) -> f32 {
    2.0 + 2.0 * lattice_hash(home.x as i32, count as i32, 0x3A11).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use std::f32::consts::TAU;
    use std::ops::RangeInclusive;
    use std::time::Duration;

    use super::super::movement::Wildlife;
    use super::super::mutants::{Mutant, move_mutants, traversable};
    use super::super::{CreatureSound, Cue, Kind, Route, Terrain};
    use super::*;
    use crate::player::{Died, Player};
    use crate::world::cordon::in_zone;
    use crate::zone::{Anomaly, AnomalyDischarged, AnomalyKind, Cycle};

    const TICK: f32 = 0.025;

    /// A Mutt's patrol ground and a heading along which every meter in
    /// `span` is open ground in the Zone.
    fn open_line(terrain: &Terrain, span: RangeInclusive<i32>) -> (Vec2, Vec2) {
        super::super::mutants::routes(terrain)
            .into_iter()
            .filter(|(kind, _)| *kind == Kind::Mutt)
            .flat_map(|(_, route)| {
                (0..24).map(move |i| (route.center, Vec2::from_angle(i as f32 * TAU / 24.0)))
            })
            .find(|&(origin, heading)| {
                span.clone().all(|n| {
                    let at = origin + heading * n as f32;
                    traversable(terrain, at) && in_zone(at)
                })
            })
            .expect("an open line through a Mutt's ground")
    }

    /// A mutant of `kind` at home at `origin`, standing `at` meters along
    /// `heading`, anomalies of a kind at meters along it, the stalker at a
    /// meter along it or, with `None`, far off to the side.
    struct Den {
        app: App,
        mutant: Entity,
        origin: Vec2,
        heading: Vec2,
        terrain: Terrain,
        heard: Vec<(f32, Cue)>,
        elapsed: f32,
    }

    impl Den {
        fn new(
            kind: Kind,
            at: f32,
            anomalies: &[(AnomalyKind, f32)],
            stalker: Option<f32>,
        ) -> Self {
            let terrain = Terrain::new();
            let (origin, heading) = open_line(&terrain, -24..=12);
            let ground = |along: Vec2| along.extend(terrain.mesh_height_at(along)).xzy();
            let home = Route {
                center: origin,
                radius: Vec2::ZERO,
                phase: 0.0,
                speed: 0.0,
            };
            let motion = Wildlife::new(kind, home, None);
            let mut pose = motion.initial_pose(&terrain);
            pose.translation = ground(origin + heading * at);
            let mut app = App::new();
            app.insert_resource(Time::<()>::default())
                .insert_resource(terrain.clone())
                .add_message::<Died>()
                .add_message::<CreatureSound>()
                .add_message::<AnomalyDischarged>()
                .add_systems(Update, move_mutants);
            for (index, &(anomaly, along)) in anomalies.iter().enumerate() {
                app.world_mut().spawn((
                    Anomaly::new(anomaly, index as u16),
                    Cycle::default(),
                    GlobalTransform::from_translation(ground(origin + heading * along)),
                ));
            }
            let stalker = stalker.map_or(origin + heading.perp() * 100.0, |along| {
                origin + heading * along
            });
            app.world_mut().spawn((
                Player::default(),
                Transform::from_translation(ground(stalker)),
            ));
            let mutant = app
                .world_mut()
                .spawn((Mutant::new(kind, home), motion, pose))
                .id();
            Self {
                app,
                mutant,
                origin,
                heading,
                terrain,
                heard: Vec::new(),
                elapsed: 0.0,
            }
        }

        /// Where the mutant stands, in meters along the heading.
        fn along(&self) -> f32 {
            let pose = self.app.world().get::<Transform>(self.mutant).unwrap();
            (pose.translation.xz() - self.origin).dot(self.heading)
        }

        /// How far the mutant stands from its home.
        fn from_home(&self) -> f32 {
            let pose = self.app.world().get::<Transform>(self.mutant).unwrap();
            pose.translation.xz().distance(self.origin)
        }

        fn discharge(&mut self, along: f32) {
            let at = self.origin + self.heading * along;
            let at = at.extend(self.terrain.mesh_height_at(at)).xzy();
            self.app
                .world_mut()
                .resource_mut::<Messages<AnomalyDischarged>>()
                .write(AnomalyDischarged {
                    index: 0,
                    kind: AnomalyKind::Lightning,
                    at,
                });
        }

        /// Runs `seconds`, returning the farthest it stepped in one tick.
        fn run(&mut self, seconds: f32) -> f32 {
            let mut stride: f32 = 0.0;
            for _ in 0..(seconds / TICK).round() as u32 {
                let before = self.along();
                self.app
                    .world_mut()
                    .resource_mut::<Time>()
                    .advance_by(Duration::from_secs_f32(TICK));
                self.app.update();
                self.elapsed += TICK;
                stride = stride.max((self.along() - before).abs());
                let elapsed = self.elapsed;
                self.heard.extend(
                    self.app
                        .world_mut()
                        .resource_mut::<Messages<CreatureSound>>()
                        .drain()
                        .map(|sound| (elapsed, sound.cue)),
                );
            }
            stride
        }

        fn heard(&self, cue: Cue) -> Vec<f32> {
            self.heard
                .iter()
                .filter(|(_, heard)| *heard == cue)
                .map(|(at, _)| *at)
                .collect()
        }
    }

    #[test]
    // Inside a bald's whine radius but out of its keep-out, a resting Mutt
    // whines at once and then every 2 to 4 s, and never calls; away from
    // it, it calls as it always did.
    fn a_mutt_whines_every_two_to_four_seconds_and_stops_calling_by_an_anomaly() {
        let mut uneasy = Den::new(Kind::Mutt, 0.0, &[(AnomalyKind::MosquitoBald, 12.0)], None);
        uneasy.run(30.0);
        let whines = uneasy.heard(Cue::Whine);
        assert!(whines.len() >= 8 && whines[0] <= TICK, "{whines:?}");
        for gap in whines.windows(2).map(|pair| pair[1] - pair[0]) {
            assert!((2.0 - TICK..=4.0 + TICK).contains(&gap), "{whines:?}");
        }
        assert!(uneasy.heard(Cue::Call).is_empty());

        let mut easy = Den::new(Kind::Mutt, 0.0, &[], None);
        easy.run(30.0);
        assert!(easy.heard(Cue::Whine).is_empty());
        assert!(!easy.heard(Cue::Call).is_empty());
    }

    #[test]
    // Patrolling home to a bald, a Mutt stops at its keep-out; chasing the
    // stalker beyond it, it walks straight in, slowed to a walk.
    fn a_patrolling_mutt_keeps_out_of_a_bald_but_a_chase_lures_it_in() {
        let bald = (AnomalyKind::MosquitoBald, 0.0);
        let edge = AnomalyKind::MosquitoBald.radius();
        let mut patrol = Den::new(Kind::Mutt, 10.0, &[bald], None);
        let mut nearest = f32::INFINITY;
        for _ in 0..40 {
            patrol.run(0.2);
            nearest = nearest.min(patrol.from_home());
        }
        assert!(nearest >= edge + 4.0 - 0.05, "came to {nearest} m");
        assert!(nearest < edge + 4.5, "never came home: {nearest} m");

        let mut chase = Den::new(Kind::Mutt, 10.0, &[bald], Some(-(edge + 4.0)));
        let mut nearest = f32::INFINITY;
        let mut stride: f32 = 0.0;
        for _ in 0..30 {
            stride = stride.max(chase.run(0.2));
            nearest = nearest.min(chase.along().abs());
        }
        assert!(nearest < edge, "stayed out at {nearest} m");
        assert!(stride <= 1.25 * TICK * 1.05, "ran {} m/s", stride / TICK);
        assert_eq!(chase.heard(Cue::Growl).len(), 1);
    }

    #[test]
    // A discharge within 40 m sends a Mutt bolting with one yelp, however
    // many go off; one farther off, or a Chimera, pays no heed.
    fn a_mutt_bolts_from_a_discharge_within_forty_meters_with_one_yelp() {
        let mut mutt = Den::new(Kind::Mutt, 0.0, &[], None);
        mutt.run(0.25);
        mutt.discharge(30.0);
        mutt.discharge(31.0);
        mutt.run(1.0);
        mutt.discharge(30.0);
        mutt.run(3.0);
        assert_eq!(mutt.heard(Cue::Yelp).len(), 1);
        assert!(mutt.along() < -8.0, "fled to {} m", mutt.along());

        for (kind, along) in [(Kind::Mutt, 41.0), (Kind::Chimera, 30.0)] {
            let mut calm = Den::new(kind, 0.0, &[], None);
            calm.run(0.25);
            calm.discharge(along);
            calm.run(3.0);
            assert!(calm.heard(Cue::Yelp).is_empty(), "{kind:?}");
            assert!(calm.along().abs() < 0.5, "{kind:?} moved");
        }
    }

    #[test]
    fn a_step_into_a_keep_out_is_deeper_only_toward_the_anomaly() {
        // A bald 4.5 m across, its keep-out 4 m beyond, the Mutt 9 m out.
        let fences = [Fence {
            center: Vec3::new(-9.0, 0.0, 0.0),
            link: None,
            footprint: Footprint::round(4.5),
            keep: 4.0,
        }];
        assert!(deeper(&fences, Vec2::new(-1.0, 0.0)));
        assert!(!deeper(&fences, Vec2::new(-0.4, 0.0)));
        assert!(!deeper(&fences, Vec2::new(1.0, 0.0)));
        // Already inside: stepping out, or along, is allowed.
        let inside = [Fence {
            center: Vec3::new(-6.0, 0.0, 0.0),
            ..fences[0]
        }];
        assert!(!deeper(&inside, Vec2::new(0.5, 0.0)));
        assert!(deeper(&inside, Vec2::new(-0.5, 0.0)));
        assert!(!deeper(&[], Vec2::new(-5.0, 0.0)));
    }
}
