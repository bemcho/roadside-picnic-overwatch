//! Explosions: a machine a Perimeter gun brings down blows up where it stands.
//! A [`Blast`] message sets one off: a flash that lights the ground around it,
//! a fireball of glowing puffs that swell and cool from white through orange
//! to dull red, sparks thrown on arcs, a scatter of hot debris that bounces
//! and settles, and a column of smoke that rises, spreads and thins. Every
//! blast shares one kit of meshes and materials (`BlastKit`); a puff moves on
//! to the next material as it ages rather than having one of its own. A
//! machine an anomaly wrecked smoulders (`Smoulder`): now and then a few
//! sparks and a wisp of smoke from the same kit.

use std::f32::consts::TAU;

use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::prelude::*;

use super::WorldRoot;
use super::terrain::{Terrain, lattice_hash};

/// Puffs, sparks and pieces in one blast.
const FIRE: u32 = 16;
const SPARKS: u32 = 28;
const DEBRIS: u32 = 9;
const SMOKE: u32 = 14;
/// The flash's peak in lumens, its reach and how long it takes to fade, in seconds.
const FLASH_PEAK: f32 = 6.0e7;
const FLASH_RANGE: f32 = 45.0;
const FLASH_FADE: f32 = 0.7;
/// The longest any part of a blast lasts: the smoke's life after its delay.
const LONGEST: f32 = 9.5;
const GRAVITY: f32 = 9.8;
/// Emissive of the fireball's stages in physical units, for the daytime exposure
/// (EV 13): white hot past the muzzle flash, cooling to an ember.
const FIRE_STAGES: [(f32, f32, f32, f32); 5] = [
    (1.0, 0.85, 0.55, 200_000.0),
    (1.0, 0.62, 0.22, 110_000.0),
    (1.0, 0.42, 0.08, 60_000.0),
    (1.0, 0.26, 0.04, 30_000.0),
    (0.8, 0.13, 0.03, 10_000.0),
];
/// Smoke's grey and opacity as it lightens and thins.
const SMOKE_STAGES: [(f32, f32); 5] = [
    (0.2, 0.65),
    (0.26, 0.48),
    (0.31, 0.3),
    (0.34, 0.18),
    (0.36, 0.08),
];
const SPARK_GLOW: f32 = 150_000.0;
/// Seconds between a wreck's wisps, the shortest and the longest: sparse,
/// a tell for the eye that lingers, not a fire.
const SMOULDER_EVERY: (f32, f32) = (7.0, 19.0);
/// Sparks in a wisp.
const WISP_SPARKS: u32 = 3;

/// Sets off a blast at `at`, scaled to a body `size` meters tall.
#[derive(Message, Clone, Copy, Debug)]
pub(crate) struct Blast {
    pub(crate) at: Vec3,
    pub(crate) size: f32,
}

/// The meshes and materials every blast shares.
#[derive(Resource)]
pub(super) struct BlastKit {
    puff: Handle<Mesh>,
    shard: Handle<Mesh>,
    fire: [Handle<StandardMaterial>; FIRE_STAGES.len()],
    smoke: [Handle<StandardMaterial>; SMOKE_STAGES.len()],
    spark: Handle<StandardMaterial>,
    metal: Handle<StandardMaterial>,
}

pub(super) fn prepare_blast_kit(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let mut glow = |color: LinearRgba| {
        materials.add(StandardMaterial {
            // Lit but black and matte, so only the glow adds to what is behind
            // (an unlit material would show its black base color alone).
            base_color: Color::BLACK,
            emissive: color,
            perceptual_roughness: 1.0,
            reflectance: 0.0,
            alpha_mode: AlphaMode::Add,
            fog_enabled: false,
            ..default()
        })
    };
    let fire = FIRE_STAGES.map(|(r, g, b, glow_at)| glow(LinearRgba::rgb(r, g, b) * glow_at));
    let spark = glow(LinearRgba::rgb(1.0, 0.75, 0.35) * SPARK_GLOW);
    let smoke = SMOKE_STAGES.map(|(grey, alpha)| {
        materials.add(StandardMaterial {
            base_color: Color::srgba(grey, grey, grey * 0.95, alpha),
            alpha_mode: AlphaMode::Blend,
            perceptual_roughness: 1.0,
            reflectance: 0.0,
            ..default()
        })
    });
    let metal = materials.add(StandardMaterial {
        base_color: Color::srgb(0.08, 0.07, 0.07),
        emissive: LinearRgba::rgb(1.0, 0.3, 0.05) * 2_000.0,
        metallic: 0.8,
        perceptual_roughness: 0.6,
        ..default()
    });
    commands.insert_resource(BlastKit {
        puff: meshes.add(Sphere::new(1.0).mesh().ico(2).expect("a low ico sphere")),
        shard: meshes.add(Cuboid::new(1.0, 0.35, 0.6)),
        fire,
        smoke,
        spark,
        metal,
    });
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Mote {
    Fire,
    Smoke,
    Spark,
    Debris,
}

/// One part of a blast, flying in world space.
#[derive(Component, Clone, Copy, Debug)]
pub(super) struct Particle {
    mote: Mote,
    velocity: Vec3,
    /// Seconds before it shows, then how long it lasts.
    delay: f32,
    life: f32,
    age: f32,
    /// Its size at full growth, and how fast it tumbles (debris only).
    size: f32,
    spin: Vec3,
    stage: usize,
}

impl Particle {
    /// How far through its life it is, 0 to 1, or `None` before it shows.
    fn progress(&self) -> Option<f32> {
        let age = self.age - self.delay;
        (age >= 0.0).then(|| (age / self.life).min(1.0))
    }

    /// Its material stage at `progress` of its life, of `stages`.
    fn stage_at(progress: f32, stages: usize) -> usize {
        ((progress * stages as f32) as usize).min(stages - 1)
    }

    /// Moves it on by `dt` seconds: drag and lift for fire and smoke, falling and
    /// bouncing off `ground` for sparks and debris.
    fn advance(&mut self, pose: &mut Transform, dt: f32, ground: f32) {
        self.age += dt;
        let Some(progress) = self.progress() else {
            return;
        };
        match self.mote {
            Mote::Fire => {
                self.velocity *= (-3.2 * dt).exp();
                self.velocity.y += 2.5 * dt;
                let swell = 1.0 - (-progress * 7.0).exp();
                pose.scale = Vec3::splat(self.size * (0.3 + 0.9 * swell) * (1.0 - 0.35 * progress));
            }
            Mote::Smoke => {
                self.velocity *= (-0.9 * dt).exp();
                self.velocity.y += (2.0 - self.velocity.y) * dt;
                pose.scale = Vec3::splat(self.size * (0.5 + 1.8 * progress.sqrt()));
            }
            Mote::Spark | Mote::Debris => {
                self.velocity.y -= GRAVITY * dt;
                self.velocity *= (-0.4 * dt).exp();
            }
        }
        pose.translation += self.velocity * dt;
        match self.mote {
            Mote::Spark => {
                // A streak along its flight.
                if let Some(along) = self.velocity.try_normalize() {
                    pose.rotation = Quat::from_rotation_arc(Vec3::Z, along);
                }
                let streak = (self.velocity.length() * 0.03).clamp(0.08, 0.6);
                pose.scale = Vec3::new(0.05, 0.05, streak) * (1.0 - progress * 0.6);
                if pose.translation.y < ground {
                    self.age = self.delay + self.life;
                }
            }
            Mote::Debris => {
                if pose.translation.y < ground {
                    pose.translation.y = ground;
                    self.velocity.y = -self.velocity.y * 0.3;
                    self.velocity.x *= 0.5;
                    self.velocity.z *= 0.5;
                    self.spin *= 0.5;
                }
                pose.rotation *= Quat::from_scaled_axis(self.spin * dt);
            }
            _ => {}
        }
    }
}

/// A blast's parts, despawned with it once its smoke has cleared.
#[derive(Component)]
pub(super) struct BlastRoot {
    age: f32,
}

/// The flash at a blast's heart.
#[derive(Component)]
pub(super) struct Flash {
    age: f32,
}

/// The blast's parts, fixed by its `number`: where each sets off, how fast and how big.
fn particles(number: u32, size: f32) -> Vec<(Particle, Vec3)> {
    let roll = |i: u32, salt: u32| lattice_hash(number as i32, i as i32, 0xB1A5 + salt);
    let direction = |i: u32, salt: u32, lift: f32| {
        let around = Vec2::from_angle(roll(i, salt) * TAU);
        let up = lift + (1.0 - lift) * roll(i, salt + 1);
        Vec3::new(around.x, 0.0, around.y) * (1.0 - up * up).sqrt() + Vec3::Y * up
    };
    let part = |mote, velocity, delay, life, size, spin| Particle {
        mote,
        velocity,
        delay,
        life,
        age: 0.0,
        size,
        spin,
        stage: 0,
    };
    let mut parts = Vec::new();
    for i in 0..FIRE {
        let out = direction(i, 0, 0.1);
        let fire = part(
            Mote::Fire,
            out * size * (2.0 + 4.0 * roll(i, 2)),
            0.06 * roll(i, 3),
            1.4 + 0.8 * roll(i, 4),
            size * (0.6 + 0.4 * roll(i, 5)),
            Vec3::ZERO,
        );
        parts.push((fire, out * size * 0.2));
    }
    for i in 0..SPARKS {
        let out = direction(i, 10, 0.25);
        let spark = part(
            Mote::Spark,
            out * (9.0 + 14.0 * roll(i, 12)),
            0.0,
            0.7 + 0.9 * roll(i, 13),
            1.0,
            Vec3::ZERO,
        );
        parts.push((spark, Vec3::ZERO));
    }
    for i in 0..DEBRIS {
        let out = direction(i, 20, 0.35);
        let spin = direction(i, 23, 0.0) * (4.0 + 8.0 * roll(i, 24));
        let piece = part(
            Mote::Debris,
            out * (5.0 + 7.0 * roll(i, 22)),
            0.0,
            3.5 + 1.5 * roll(i, 25),
            size * (0.12 + 0.12 * roll(i, 26)),
            spin,
        );
        parts.push((piece, Vec3::ZERO));
    }
    for i in 0..SMOKE {
        let out = direction(i, 30, 0.2);
        let smoke = part(
            Mote::Smoke,
            out * (1.5 + 2.5 * roll(i, 32)),
            0.4 + 0.8 * roll(i, 33),
            4.5 + 3.0 * roll(i, 34),
            size * (0.35 + 0.25 * roll(i, 35)),
            Vec3::ZERO,
        );
        parts.push((smoke, out * size * 0.8));
    }
    parts
}

/// A wreck that smoulders: every so often a few sparks and a wisp of smoke.
#[derive(Component, Clone, Copy, Debug)]
pub(crate) struct Smoulder {
    seed: u32,
    wisps: u32,
    wait: f32,
}

impl Smoulder {
    /// One fixed by `seed` (its remains id): when its wisps come and how
    /// each goes.
    pub(crate) fn new(seed: u64) -> Self {
        let mut smoulder = Self {
            seed: seed as u32,
            wisps: 0,
            wait: 0.0,
        };
        smoulder.wait = smoulder.next_wait();
        smoulder
    }

    fn roll(&self, i: u32, salt: u32) -> f32 {
        lattice_hash(self.seed as i32, self.wisps as i32, 0x5A0C + 16 * i + salt)
    }

    fn next_wait(&self) -> f32 {
        let (shortest, longest) = SMOULDER_EVERY;
        shortest + (longest - shortest) * self.roll(0, 0)
    }

    /// The parts of its next wisp from a body `size` meters tall: sparks
    /// that hop and fall back, and one puff that rises and thins.
    fn wisp(&self, size: f32) -> Vec<(Particle, Vec3)> {
        let part = |mote, velocity, life, size| Particle {
            mote,
            velocity,
            delay: 0.0,
            life,
            age: 0.0,
            size,
            spin: Vec3::ZERO,
            stage: 0,
        };
        let mut parts: Vec<(Particle, Vec3)> = (0..WISP_SPARKS)
            .map(|i| {
                let around = Vec2::from_angle(self.roll(i, 1) * TAU) * 0.8;
                let velocity = Vec3::new(around.x, 1.5 + 2.0 * self.roll(i, 2), around.y);
                (
                    part(Mote::Spark, velocity, 0.4 + 0.4 * self.roll(i, 3), 1.0),
                    Vec3::ZERO,
                )
            })
            .collect();
        let smoke = part(
            Mote::Smoke,
            Vec3::Y * 0.4,
            4.0 + 2.0 * self.roll(9, 4),
            size * 0.18,
        );
        parts.push((smoke, Vec3::ZERO));
        parts
    }
}

/// Lets each smouldering wreck give off its next wisp when it is due.
pub(super) fn smoulder_wrecks(
    mut commands: Commands,
    time: Res<Time>,
    kit: Option<Res<BlastKit>>,
    mut wrecks: Query<(&mut Smoulder, &GlobalTransform, &InheritedVisibility)>,
) {
    let Some(kit) = kit else {
        return;
    };
    let dt = time.delta_secs();
    for (mut smoulder, pose, visible) in &mut wrecks {
        smoulder.wait -= dt;
        if smoulder.wait > 0.0 {
            continue;
        }
        let (scale, _, at) = pose.to_scale_rotation_translation();
        if visible.get() {
            let at = at + Vec3::Y * scale.y * 0.3;
            set_off(&mut commands, &kit, at, smoulder.wisp(scale.y), None);
        }
        smoulder.wisps += 1;
        smoulder.wait = smoulder.next_wait();
    }
}

/// Sets off each blast sent: its flash and every part, hidden until it shows.
pub(super) fn set_off_blasts(
    mut commands: Commands,
    kit: Option<Res<BlastKit>>,
    mut blasts: MessageReader<Blast>,
    mut count: Local<u32>,
) {
    let Some(kit) = kit else {
        blasts.clear();
        return;
    };
    for blast in blasts.read() {
        *count = count.wrapping_add(1);
        let flash = (
            Flash { age: 0.0 },
            PointLight {
                color: Color::srgb(1.0, 0.65, 0.3),
                intensity: FLASH_PEAK,
                range: FLASH_RANGE,
                shadow_maps_enabled: false,
                ..default()
            },
        );
        set_off(
            &mut commands,
            &kit,
            blast.at,
            particles(*count, blast.size),
            Some(flash),
        );
    }
}

/// Spawns `parts` around `at` under one root cleared once its smoke is
/// gone, with `flash` at its heart if given.
fn set_off(
    commands: &mut Commands,
    kit: &BlastKit,
    at: Vec3,
    parts: Vec<(Particle, Vec3)>,
    flash: Option<(Flash, PointLight)>,
) {
    let root = commands
        .spawn((
            WorldRoot,
            Name::new("Blast"),
            BlastRoot { age: 0.0 },
            Transform::IDENTITY,
            Visibility::default(),
        ))
        .id();
    if let Some(flash) = flash {
        commands.spawn((ChildOf(root), flash, Transform::from_translation(at)));
    }
    for (particle, offset) in parts {
        let (mesh, material) = match particle.mote {
            Mote::Fire => (&kit.puff, &kit.fire[0]),
            Mote::Smoke => (&kit.puff, &kit.smoke[0]),
            Mote::Spark => (&kit.puff, &kit.spark),
            Mote::Debris => (&kit.shard, &kit.metal),
        };
        commands.spawn((
            ChildOf(root),
            particle,
            Mesh3d(mesh.clone()),
            MeshMaterial3d(material.clone()),
            Transform::from_translation(at + offset).with_scale(Vec3::ZERO),
            Visibility::Hidden,
            NotShadowCaster,
            NotShadowReceiver,
        ));
    }
}

/// Moves every blast's parts on, fades its flash, and clears it once its smoke is gone.
pub(super) fn burn_blasts(
    mut commands: Commands,
    time: Res<Time>,
    terrain: Res<Terrain>,
    kit: Option<Res<BlastKit>>,
    mut roots: Query<(Entity, &mut BlastRoot)>,
    mut flashes: Query<(&mut Flash, &mut PointLight)>,
    mut particles: Query<(
        &mut Particle,
        &mut Transform,
        &mut Visibility,
        &mut MeshMaterial3d<StandardMaterial>,
    )>,
) {
    let dt = time.delta_secs();
    let Some(kit) = kit else {
        return;
    };
    if dt <= 0.0 {
        return;
    }
    for (entity, mut root) in &mut roots {
        root.age += dt;
        if root.age >= LONGEST {
            commands.entity(entity).despawn();
        }
    }
    for (mut flash, mut light) in &mut flashes {
        flash.age += dt;
        let fade = (1.0 - flash.age / FLASH_FADE).max(0.0);
        light.intensity = FLASH_PEAK * fade * fade;
    }
    for (mut particle, mut pose, mut visibility, mut material) in &mut particles {
        let ground = terrain.mesh_height_at(pose.translation.xz());
        particle.advance(&mut pose, dt, ground);
        let Some(progress) = particle.progress() else {
            continue;
        };
        let shown = progress < 1.0;
        visibility.set_if_neq(if shown {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
        let stages = match particle.mote {
            Mote::Fire => &kit.fire[..],
            Mote::Smoke => &kit.smoke[..],
            _ => continue,
        };
        let stage = Particle::stage_at(progress, stages.len());
        if stage != particle.stage {
            particle.stage = stage;
            material.0 = stages[stage].clone();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn a_blast_flings_fire_sparks_debris_and_smoke_that_all_end_in_time() {
        let parts = particles(1, 2.3);
        let count = |mote| parts.iter().filter(|(p, _)| p.mote == mote).count() as u32;
        assert_eq!(
            (
                count(Mote::Fire),
                count(Mote::Spark),
                count(Mote::Debris),
                count(Mote::Smoke)
            ),
            (FIRE, SPARKS, DEBRIS, SMOKE)
        );
        for (particle, _) in &parts {
            assert!(particle.delay + particle.life < LONGEST, "{particle:?}");
            if particle.mote != Mote::Smoke {
                // Thrown out and up, never down into the ground.
                assert!(particle.velocity.y >= 0.0, "{particle:?}");
            }
        }
        assert_ne!(
            particles(2, 2.3)[0].0.velocity,
            parts[0].0.velocity,
            "each blast differs"
        );
    }

    #[test]
    fn fire_swells_and_cools_smoke_rises_and_debris_comes_to_rest() {
        let parts = particles(3, 2.0);
        let pick = |mote| parts.iter().find(|(p, _)| p.mote == mote).expect("part").0;
        let (mut fire, mut smoke, mut piece) =
            (pick(Mote::Fire), pick(Mote::Smoke), pick(Mote::Debris));
        let (mut fire_at, mut smoke_at, mut piece_at) = (
            Transform::default(),
            Transform::default(),
            Transform::default(),
        );
        let mut sizes = Vec::new();
        let dt = 1.0 / 60.0;
        for _ in 0..600 {
            fire.advance(&mut fire_at, dt, -10.0);
            smoke.advance(&mut smoke_at, dt, -10.0);
            piece.advance(&mut piece_at, dt, 0.0);
            sizes.push(fire_at.scale.x);
        }
        assert!(sizes[20] > sizes[2], "the fireball swells");
        assert_eq!(Particle::stage_at(0.0, 5), 0);
        assert_eq!(Particle::stage_at(0.99, 5), 4);
        assert_eq!(Particle::stage_at(1.0, 5), 4);
        assert!(
            smoke_at.translation.y > 4.0,
            "smoke rises: {}",
            smoke_at.translation
        );
        assert!(piece_at.translation.y.abs() < 0.05 && piece.velocity.length() < 0.5);
    }

    #[test]
    fn a_blast_sets_off_fades_its_flash_and_clears_away() {
        let mut app = App::new();
        app.insert_resource(Time::<()>::default())
            .insert_resource(Terrain::new())
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<StandardMaterial>>()
            .add_message::<Blast>()
            .add_systems(Startup, prepare_blast_kit)
            .add_systems(Update, (set_off_blasts, burn_blasts).chain());
        app.update();
        let at = Vec3::new(600.0, 30.0, 0.0);
        app.world_mut().write_message(Blast { at, size: 2.3 });
        let step = |app: &mut App, seconds: f32| {
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(Duration::from_secs_f32(seconds));
            app.update();
        };
        step(&mut app, 0.05);
        let world = app.world_mut();
        let parts = world.query::<&Particle>().iter(world).count() as u32;
        assert_eq!(parts, FIRE + SPARKS + DEBRIS + SMOKE);
        let bright = world
            .query::<&PointLight>()
            .single(world)
            .expect("flash")
            .intensity;
        for _ in 0..20 {
            step(&mut app, 0.05);
        }
        let world = app.world_mut();
        let dim = world
            .query::<&PointLight>()
            .single(world)
            .expect("flash")
            .intensity;
        assert!(
            bright > FLASH_PEAK * 0.5 && dim == 0.0,
            "{bright} then {dim}"
        );
        for _ in 0..(LONGEST / 0.25) as usize + 2 {
            step(&mut app, 0.25);
        }
        let world = app.world_mut();
        assert_eq!(world.query::<&BlastRoot>().iter(world).count(), 0);
    }
}
