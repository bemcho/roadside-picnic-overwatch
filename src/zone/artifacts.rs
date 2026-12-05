//! The Zone's artifacts (design 9): born of the anomalies, each kind of
//! anomaly breeding its own few kinds (`brood`), lying just outside the
//! footprint's edge, and a few common ones loose in the open. Where each lies
//! is baked offline (`artifact_bake.rs`, `bake_artifacts`) into the generated
//! table `artifacts/rows.rs`; an artifact's row there is its ID in the save,
//! so a later bake may only append. The hangar's showcase
//! (`world/base/artifacts.rs`) is decorative and separate: this reuses its
//! models (`ARTIFACT_PREVIEWS`) and copy (`ARTIFACT_COPY`) only.

use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::prelude::*;
use bevy::world_serialization::WorldInstanceReady;

#[cfg(test)]
use super::anomalies::AnomalyKind;
use super::collect::{Claimed, Collectible, Hoard};
use super::inventory::Weight;
use super::{ZoneRoot, ZoneRun};
use crate::assets::{
    self,
    gpu_scans::{GpuScans, UPLOAD_LEAD},
};
use crate::player::Player;
use crate::world::{Describe, Place, Terrain, detail_range, range_scene_meshes};

/// The fourteen artifacts, in `ARTIFACT_PREVIEWS` and `ARTIFACT_COPY` order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) enum ArtifactKind {
    DeathLamp,
    GoldenSphere,
    Itcher,
    LobsterEyes,
    SpinningRing,
    Sponge,
    WhiteRing,
    WrigglingMagnet,
    BlackSpark,
    Bracelet,
    Empty,
    FullEmpty,
    PinsNeedles,
    SoSo,
}

/// How often an artifact turns up where its anomaly breeds it. The brood,
/// the tiers and the nest band are the bake's (`cfg(test)`): the game reads
/// only the baked table.
#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tier {
    Common,
    Uncommon,
    Rare,
    /// The Golden Sphere: one, at the crater's floor, never scattered.
    Unique,
}

#[cfg(test)]
impl Tier {
    /// Its weight in a brood's pick.
    pub(crate) fn weight(self) -> f32 {
        match self {
            Self::Common => 6.0,
            Self::Uncommon => 3.0,
            Self::Rare => 1.0,
            Self::Unique => 0.0,
        }
    }
}

impl ArtifactKind {
    pub(crate) const ALL: [Self; 14] = [
        Self::DeathLamp,
        Self::GoldenSphere,
        Self::Itcher,
        Self::LobsterEyes,
        Self::SpinningRing,
        Self::Sponge,
        Self::WhiteRing,
        Self::WrigglingMagnet,
        Self::BlackSpark,
        Self::Bracelet,
        Self::Empty,
        Self::FullEmpty,
        Self::PinsNeedles,
        Self::SoSo,
    ];

    /// Its place in `ARTIFACT_PREVIEWS` and `ARTIFACT_COPY`.
    pub(crate) fn index(self) -> usize {
        self as usize
    }

    #[cfg(test)]
    pub(crate) fn tier(self) -> Tier {
        match self {
            Self::Empty
            | Self::SoSo
            | Self::Bracelet
            | Self::WhiteRing
            | Self::Sponge
            | Self::PinsNeedles => Tier::Common,
            Self::BlackSpark
            | Self::LobsterEyes
            | Self::SpinningRing
            | Self::WrigglingMagnet
            | Self::Itcher => Tier::Uncommon,
            Self::FullEmpty | Self::DeathLamp => Tier::Rare,
            Self::GoldenSphere => Tier::Unique,
        }
    }

    /// Its medium model, the same file the hangar showcases.
    pub(crate) fn model(self) -> &'static str {
        assets::ARTIFACT_PREVIEWS[self.index()]
    }

    /// Its native 4K scan, where the medium model is a smaller copy of one.
    pub(crate) fn scan(self) -> Option<&'static str> {
        let scan = match self {
            Self::BlackSpark => 0,
            Self::Bracelet => 1,
            Self::Empty => 2,
            Self::FullEmpty => 3,
            Self::PinsNeedles => 4,
            Self::SoSo => 5,
            _ => return None,
        };
        Some(assets::ARTIFACT_SCANS[scan])
    }

    /// How big it lies in the Zone, in meters: the models are normalized to
    /// about 1 m, and an empty's discs stand eighteen inches apart.
    pub(crate) fn size(self) -> f32 {
        match self {
            Self::Empty | Self::FullEmpty => 0.45,
            Self::DeathLamp => 0.35,
            Self::GoldenSphere => 0.5,
            Self::Itcher | Self::SpinningRing | Self::Sponge | Self::WrigglingMagnet => 0.3,
            Self::WhiteRing => 0.28,
            Self::LobsterEyes => 0.25,
            Self::PinsNeedles => 0.22,
            Self::BlackSpark | Self::Bracelet => 0.2,
            Self::SoSo => 0.18,
        }
    }

    /// What it weighs on a stalker: lamps and empties full of their liquid
    /// are lifted by two (`zone::inventory`).
    pub(crate) fn weight(self) -> Weight {
        match self {
            Self::DeathLamp | Self::FullEmpty | Self::GoldenSphere => Weight::Big,
            _ => Weight::Small,
        }
    }

    /// The tint of its faint glow.
    pub(crate) fn tint(self) -> LinearRgba {
        match self {
            Self::DeathLamp => LinearRgba::rgb(0.65, 0.5, 1.0),
            Self::GoldenSphere | Self::Bracelet => LinearRgba::rgb(1.0, 0.7, 0.3),
            Self::Itcher => LinearRgba::rgb(1.0, 0.35, 0.2),
            Self::LobsterEyes => LinearRgba::rgb(0.4, 1.0, 0.95),
            Self::SpinningRing | Self::WhiteRing => LinearRgba::rgb(0.95, 0.95, 1.0),
            Self::Sponge => LinearRgba::rgb(0.75, 1.0, 0.35),
            Self::WrigglingMagnet => LinearRgba::rgb(0.35, 0.55, 1.0),
            Self::BlackSpark => LinearRgba::rgb(0.6, 0.15, 0.5),
            Self::Empty => LinearRgba::rgb(1.0, 0.55, 0.3),
            Self::FullEmpty => LinearRgba::rgb(0.25, 0.6, 1.0),
            Self::PinsNeedles => LinearRgba::rgb(0.3, 0.9, 1.0),
            Self::SoSo => LinearRgba::rgb(0.6, 1.0, 0.6),
        }
    }
}

/// What `kind` of anomaly breeds (spec 9, R1); a drifting shimmer nothing.
#[cfg(test)]
pub(crate) fn brood(kind: AnomalyKind) -> &'static [ArtifactKind] {
    use ArtifactKind::*;
    match kind {
        AnomalyKind::MosquitoBald => &[Empty, SpinningRing, FullEmpty],
        AnomalyKind::MeatGrinder => &[Bracelet, WrigglingMagnet, DeathLamp],
        AnomalyKind::WitchsJelly => &[Sponge, LobsterEyes],
        AnomalyKind::BurningFluff => &[PinsNeedles, BlackSpark],
        AnomalyKind::SilverCobweb => &[Itcher, DeathLamp],
        AnomalyKind::MerryGhost => &[WhiteRing, SpinningRing],
        AnomalyKind::Shadow => &[LobsterEyes, BlackSpark],
        AnomalyKind::Lightning => &[SoSo, PinsNeedles, WrigglingMagnet],
        AnomalyKind::HeatPatch => &[BlackSpark, Bracelet],
        AnomalyKind::CrawlingShimmer => &[],
    }
}

/// The commonest finds, lying loose in the open.
#[cfg(test)]
pub(crate) const LOOSE: [ArtifactKind; 4] = [
    ArtifactKind::Empty,
    ArtifactKind::SoSo,
    ArtifactKind::Bracelet,
    ArtifactKind::WhiteRing,
];

/// What lies by human leftovers: the common finds, a few uncommon ones.
#[cfg(test)]
pub(crate) const SITED: [ArtifactKind; 8] = [
    ArtifactKind::Empty,
    ArtifactKind::SoSo,
    ArtifactKind::Bracelet,
    ArtifactKind::WhiteRing,
    ArtifactKind::Sponge,
    ArtifactKind::PinsNeedles,
    ArtifactKind::BlackSpark,
    ArtifactKind::SpinningRing,
];

/// The kind of `brood` a `roll` in [0, 1) picks, weighted by tier.
#[cfg(test)]
pub(crate) fn pick(brood: &[ArtifactKind], roll: f32) -> Option<ArtifactKind> {
    let total: f32 = brood.iter().map(|kind| kind.tier().weight()).sum();
    let mut left = roll.clamp(0.0, 1.0) * total;
    brood
        .iter()
        .copied()
        .filter(|kind| kind.tier().weight() > 0.0)
        .find(|kind| {
            left -= kind.tier().weight();
            left < 0.0
        })
        .or_else(|| {
            brood
                .iter()
                .copied()
                .rfind(|kind| kind.tier().weight() > 0.0)
        })
}

/// An artifact lies this far outside its anomaly's edge (`footprint_edge`
/// between the two, positive outside), in meters: the stalker takes it from
/// the edge without stepping in (`NEST_MARGIN` of `collect::REACH` to spare).
#[cfg(test)]
pub(crate) const NEST: (f32, f32) = (0.2, 0.7);
/// How much of the pickup reach a nest leaves to spare from the edge.
#[cfg(test)]
pub(crate) const NEST_MARGIN: f32 = 0.2;

/// One baked artifact: what, where, and the anomaly (its placement index)
/// it was born of, or none for one lying loose or by a human leftover.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ArtifactRow {
    pub kind: ArtifactKind,
    pub at: Vec2,
    pub from: Option<u16>,
    /// Lying by a site, building, wreck, stash or prop (`artifact_bake::sited`),
    /// not in the open: no anomaly bred it, and it keeps no 150 m from the
    /// loose ones.
    pub sited: bool,
}

impl ArtifactRow {
    pub(crate) const fn born(kind: ArtifactKind, x: f32, z: f32, from: u16) -> Self {
        Self {
            kind,
            at: Vec2::new(x, z),
            from: Some(from),
            sited: false,
        }
    }

    pub(crate) const fn loose(kind: ArtifactKind, x: f32, z: f32) -> Self {
        Self {
            kind,
            at: Vec2::new(x, z),
            from: None,
            sited: false,
        }
    }

    /// One lying by a human leftover, appended after the loose ones.
    pub(crate) const fn sited(kind: ArtifactKind, x: f32, z: f32) -> Self {
        Self {
            sited: true,
            ..Self::loose(kind, x, z)
        }
    }

    /// One lying in the open, bred by no anomaly and by no leftover.
    #[cfg(test)]
    pub(crate) const fn is_loose(&self) -> bool {
        self.from.is_none() && !self.sited
    }
}

/// The baked artifacts; a row's place is its ID.
#[allow(clippy::enum_glob_use, reason = "The generated rows name kinds bare")]
pub(crate) const ARTIFACTS: &[ArtifactRow] = {
    use ArtifactKind::*;
    include!("artifacts/rows.rs")
};

/// A baked artifact lying in the Zone; its `Collectible` ID is its row.
#[derive(Component, Clone, Copy, Debug)]
pub(crate) struct ZoneArtifact {
    pub kind: ArtifactKind,
    /// Its medium model, hidden while the 4K scan shows.
    pub(super) body: Entity,
}

/// An artifact's medium model.
#[derive(Component)]
pub(crate) struct ArtifactBody;

/// An artifact's faint glow.
#[derive(Component)]
pub(crate) struct Glow;

/// The 4K scan shown over an artifact's medium model up close.
#[derive(Component)]
pub(super) struct ArtifactScan {
    artifact: Entity,
}

/// The glow's luminance in nits: a faint gleam by day at EV 13 (about a
/// third of white after exposure), plain at night (EV 9).
const GLOW_NITS: f32 = 3000.0;
/// The glow's radius, a share of the artifact's size.
const GLOW_REACH: f32 = 0.6;
/// The model and glow fade out this far past the tactical reach.
const DRAW_RANGE: (f32, f32) = (30.0, 10.0);
/// Within this many meters the 4K scan shows, where the kind has one.
const FULL_RANGE: f32 = 8.0;
/// The tooltip's span around an artifact.
const DESCRIBE_RADIUS: f32 = 0.5;

/// Lays every baked artifact under the Zone's root (after `spawn_anomalies`):
/// the kind's medium model, the same preloaded handle as the showcase's,
/// sized to a hand and turned by its row, and its faint glow. Claimed ones
/// are hidden by `hide_claimed` once the save's set is restored.
pub(super) fn spawn_artifacts(
    mut commands: Commands,
    roots: Query<Entity, With<ZoneRoot>>,
    terrain: Res<Terrain>,
    server: Res<AssetServer>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let Ok(root) = roots.single() else {
        return;
    };
    let halo = meshes.add(Sphere::new(1.0).mesh().ico(3).expect("a small icosphere"));
    let glows = ArtifactKind::ALL.map(|kind| {
        materials.add(StandardMaterial {
            base_color: Color::BLACK,
            emissive: kind.tint() * GLOW_NITS,
            perceptual_roughness: 1.0,
            reflectance: 0.0,
            alpha_mode: AlphaMode::Add,
            // Physical units: the default (0.0) leaves emissive out of the
            // exposure, which would show 3000 nits as 3000 times white.
            emissive_exposure_weight: 1.0,
            ..default()
        })
    });
    let range = detail_range(DRAW_RANGE.0, DRAW_RANGE.1);
    for (id, row) in ARTIFACTS.iter().enumerate() {
        let id = u16::try_from(id).expect("the table holds under 65 536 rows");
        let kind = row.kind;
        let size = kind.size();
        let ground = terrain.mesh_height_at(row.at);
        // The golden angle spreads the rows' headings.
        let heading = Quat::from_rotation_y(f32::from(id) * 2.399_963);
        let body = commands
            .spawn((
                ArtifactBody,
                WorldAssetRoot(server.load(GltfAssetLabel::Scene(0).from_asset(kind.model()))),
                Transform::from_scale(Vec3::splat(size)),
                range.clone(),
            ))
            .observe(range_scene_meshes)
            .id();
        let glow = commands
            .spawn((
                Glow,
                Mesh3d(halo.clone()),
                MeshMaterial3d(glows[kind.index()].clone()),
                Transform::from_xyz(0.0, size * 0.4, 0.0)
                    .with_scale(Vec3::splat(size * GLOW_REACH)),
                NotShadowCaster,
                NotShadowReceiver,
                range.clone(),
            ))
            .id();
        commands
            .spawn((
                Name::new("artifact"),
                ZoneArtifact { kind, body },
                Collectible {
                    hoard: Hoard::Artifact,
                    id,
                },
                Describe {
                    place: Place::ZoneArtifact(kind.index()),
                    radius: DESCRIBE_RADIUS,
                    height: size,
                },
                Transform::from_xyz(row.at.x, ground, row.at.y).with_rotation(heading),
                Visibility::default(),
                ChildOf(root),
            ))
            .add_children(&[body, glow]);
    }
}

/// Sets the HUD's count from the claimed artifacts whenever they change (R8):
/// it can never drift from what the save says was taken.
pub(super) fn count_artifacts(claimed: Res<Claimed>, mut run: ResMut<ZoneRun>) {
    if claimed.is_changed() {
        let count = claimed.count(Hoard::Artifact);
        run.artifacts_collected = u32::try_from(count).unwrap_or(u32::MAX);
    }
}

/// The scan a stalker at `player` wants: the nearest artifact of a scanned
/// kind within `UPLOAD_LEAD` of `FULL_RANGE`.
#[derive(Clone, Copy, Debug)]
struct Wanted {
    /// Meters past `FULL_RANGE`; 0 or less shows the scan.
    ahead: f32,
    artifact: Entity,
    scan: &'static str,
}

fn scan_to_want(
    player: Vec2,
    artifacts: impl IntoIterator<Item = (Entity, ArtifactKind, Vec2)>,
) -> Option<Wanted> {
    artifacts
        .into_iter()
        .filter_map(|(artifact, kind, at)| {
            let scan = kind.scan()?;
            let ahead = player.distance(at) - FULL_RANGE;
            (ahead < UPLOAD_LEAD).then_some(Wanted {
                ahead,
                artifact,
                scan,
            })
        })
        .min_by(|a, b| a.ahead.total_cmp(&b.ahead))
}

/// Asks `GpuScans` for the nearest unclaimed artifact's 4K scan and shows it
/// over the medium model once resident and within range, as the showcase
/// does; the medium model comes back when the stalker walks off, the
/// artifact is taken or the scan leaves the GPU.
pub(super) fn stream_artifact_scan(
    mut commands: Commands,
    mut scans: ResMut<GpuScans>,
    player: Query<&Transform, With<Player>>,
    artifacts: Query<(Entity, &ZoneArtifact, &GlobalTransform, &Visibility)>,
    shown: Query<(Entity, &ArtifactScan)>,
) {
    let wanted = player.single().ok().and_then(|player| {
        let lying = artifacts
            .iter()
            .filter(|(.., visibility)| **visibility != Visibility::Hidden)
            .map(|(entity, artifact, pose, _)| (entity, artifact.kind, pose.translation().xz()));
        scan_to_want(player.translation.xz(), lying)
    });
    if let Some(wanted) = wanted {
        scans.want(wanted.scan, wanted.ahead);
    }
    let showing = wanted
        .filter(|wanted| wanted.ahead <= 0.0)
        .and_then(|wanted| Some((wanted.artifact, scans.scene(wanted.scan)?)));

    for (entity, scan) in &shown {
        if showing
            .as_ref()
            .is_none_or(|(artifact, _)| *artifact != scan.artifact)
        {
            commands.entity(entity).despawn();
            if let Ok((_, artifact, ..)) = artifacts.get(scan.artifact) {
                commands.entity(artifact.body).insert(Visibility::Inherited);
            }
        }
    }
    let Some((entity, scene)) = showing else {
        return;
    };
    let Ok((_, artifact, ..)) = artifacts.get(entity) else {
        return;
    };
    if shown.iter().any(|(_, scan)| scan.artifact == entity) {
        return;
    }
    commands
        .spawn((
            ArtifactScan { artifact: entity },
            ChildOf(entity),
            WorldAssetRoot(scene),
            Transform::from_scale(Vec3::splat(artifact.kind.size())),
            detail_range(DRAW_RANGE.0, DRAW_RANGE.1),
            Visibility::Hidden,
        ))
        .observe(range_scene_meshes)
        .observe(reveal_artifact_scan);
}

/// Shows a resident scan and hides the medium model under it.
fn reveal_artifact_scan(
    ready: On<WorldInstanceReady>,
    scans: Query<&ArtifactScan>,
    artifacts: Query<&ZoneArtifact>,
    mut commands: Commands,
) {
    let Some(artifact) = scans
        .get(ready.entity)
        .ok()
        .and_then(|scan| artifacts.get(scan.artifact).ok())
    else {
        return;
    };
    commands.entity(ready.entity).insert(Visibility::Inherited);
    commands.entity(artifact.body).insert(Visibility::Hidden);
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::super::anomalies::placements;
    use super::super::artifact_bake::{
        APART, FOOTPRINT_GAP, LOOSE_APART, LOOSE_COUNT, Leftover, Measured, Pillars, SITED_APART,
        SITED_COUNT, SITED_REACH, anchors, artifact_ground, footprints, loose_ground,
        standing_room,
    };
    use super::super::bake::Inputs;
    use super::*;

    const ANOMALY_KINDS: [AnomalyKind; 10] = [
        AnomalyKind::MosquitoBald,
        AnomalyKind::MeatGrinder,
        AnomalyKind::WitchsJelly,
        AnomalyKind::BurningFluff,
        AnomalyKind::SilverCobweb,
        AnomalyKind::MerryGhost,
        AnomalyKind::Shadow,
        AnomalyKind::Lightning,
        AnomalyKind::HeatPatch,
        AnomalyKind::CrawlingShimmer,
    ];

    #[test]
    fn every_fixed_anomaly_breeds_and_none_the_golden_sphere() {
        for kind in ANOMALY_KINDS {
            let brood = brood(kind);
            assert_eq!(
                brood.is_empty(),
                kind == AnomalyKind::CrawlingShimmer,
                "{kind:?}"
            );
            assert!(!brood.contains(&ArtifactKind::GoldenSphere));
        }
        assert!(!LOOSE.contains(&ArtifactKind::GoldenSphere));
        assert!(LOOSE.iter().all(|kind| kind.tier() == Tier::Common));
    }

    #[test]
    fn a_pick_weighs_the_brood_by_tier() {
        let bald = brood(AnomalyKind::MosquitoBald);
        let mut counts = BTreeMap::new();
        for i in 0..1000 {
            let kind = pick(bald, i as f32 / 1000.0).expect("a bald breeds");
            *counts.entry(kind).or_insert(0) += 1;
        }
        // Empty 6, Spinning Ring 3, Full Empty 1 of every 10.
        assert_eq!(counts[&ArtifactKind::Empty], 600);
        assert_eq!(counts[&ArtifactKind::SpinningRing], 300);
        assert_eq!(counts[&ArtifactKind::FullEmpty], 100);
        assert_eq!(pick(&[], 0.5), None);
        assert_eq!(pick(bald, 1.0), Some(ArtifactKind::FullEmpty));
    }

    #[test]
    fn the_models_and_scans_match_the_showcase_files() {
        for kind in ArtifactKind::ALL {
            assert_eq!(kind.model(), assets::ARTIFACT_PREVIEWS[kind.index()]);
            if let Some(scan) = kind.scan() {
                let name = scan.rsplit('/').next().expect("a file name");
                assert!(kind.model().ends_with(name), "{kind:?}: {scan}");
            }
        }
        let scanned = ArtifactKind::ALL.iter().filter_map(|kind| kind.scan());
        assert_eq!(scanned.count(), assets::ARTIFACT_SCANS.len());
    }

    #[test]
    fn the_zone_holds_100_to_300_artifacts_none_the_golden_sphere() {
        assert!(
            (100..=300).contains(&ARTIFACTS.len()),
            "{} artifacts",
            ARTIFACTS.len()
        );
        assert!(
            ARTIFACTS
                .iter()
                .all(|row| row.kind != ArtifactKind::GoldenSphere)
        );
        let loose = ARTIFACTS.iter().filter(|row| row.is_loose()).count();
        assert_eq!(loose, LOOSE_COUNT);
    }

    #[test]
    fn each_born_artifact_nests_just_outside_its_own_anomaly() {
        let inputs = Inputs::new();
        let all = footprints(&inputs.terrain);
        for (id, row) in ARTIFACTS.iter().enumerate() {
            let Some(from) = row.from else { continue };
            let own: &Measured = &all[usize::from(from)];
            assert!(
                brood(own.kind).contains(&row.kind),
                "artifact {id}: {:?} from a {:?}",
                row.kind,
                own.kind
            );
            let edge = own.edge(&inputs.terrain, row.at);
            assert!(
                (NEST.0..=NEST.1).contains(&edge),
                "artifact {id} lies {edge:.2} m from its edge"
            );
        }
    }

    #[test]
    fn the_whole_nest_band_is_within_reach_of_a_spot_on_the_edge() {
        use crate::zone::collect::REACH;
        assert!(NEST.0 > 0.0, "outside the edge");
        assert!(NEST.1 + NEST_MARGIN <= REACH, "{NEST:?} against {REACH}");
    }

    #[test]
    fn a_stalker_on_the_edge_reaches_every_born_artifact_and_none_lies_inside() {
        use crate::zone::collect::REACH;
        let inputs = Inputs::new();
        let all = footprints(&inputs.terrain);
        for (id, row) in ARTIFACTS.iter().enumerate() {
            let Some(from) = row.from else { continue };
            let own = &all[usize::from(from)];
            // Walk from the artifact toward the anomaly until the edge.
            let toward = (own.center.xz() - row.at).normalize_or_zero();
            let mut walked = 0.0;
            while own.edge(&inputs.terrain, row.at + toward * walked) > 0.0 && walked < REACH * 2.0
            {
                walked += 0.05;
            }
            assert!(
                walked <= REACH - NEST_MARGIN + 0.05,
                "artifact {id}: {walked:.2} m from the edge"
            );
            assert!(
                // A bolt's partner pole shares its footprint (`artifact_ground`).
                all.iter()
                    .filter(|other| { other.index != from && own.link != Some(other.center.xz()) })
                    .all(|other| other.edge(&inputs.terrain, row.at) > 0.0),
                "artifact {id} lies in a footprint"
            );
        }
    }

    #[test]
    fn every_artifact_lies_on_reachable_ground_apart_from_the_rest() {
        let inputs = Inputs::new();
        let all = footprints(&inputs.terrain);
        let none = Pillars::default();
        for (id, row) in ARTIFACTS.iter().enumerate() {
            let legal = artifact_ground(&inputs, &all, &none, row.at, row.from);
            assert!(legal.is_ok(), "artifact {id} at {}: {legal:?}", row.at);
            if row.is_loose() {
                let open = loose_ground(&inputs, &all, row.at);
                assert!(open.is_ok(), "loose artifact {id}: {open:?}");
            }
            for (other, them) in ARTIFACTS.iter().enumerate().skip(id + 1) {
                let apart = row.at.distance(them.at);
                let least = if row.is_loose() && them.is_loose() {
                    LOOSE_APART
                } else {
                    APART
                };
                assert!(apart >= least, "artifacts {id} and {other}: {apart:.1} m");
            }
        }
    }

    #[test]
    // Entering the Zone lays one artifact per row under the Zone's root, its
    // model, its glow and its claim ID the row's.
    fn entering_the_zone_lays_one_artifact_per_row() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Mesh>()
            .init_asset::<StandardMaterial>()
            .init_asset::<bevy::world_serialization::WorldAsset>()
            .insert_resource(crate::world::Terrain::new());
        let world = app.world_mut();
        let root = world.spawn(super::super::ZoneRoot).id();
        world
            .run_system_cached(spawn_artifacts)
            .expect("the system runs");
        let mut ids: Vec<u16> = world
            .query::<(&ZoneArtifact, &Collectible, &ChildOf)>()
            .iter(world)
            .map(|(artifact, collectible, parent)| {
                assert_eq!(parent.parent(), root);
                assert_eq!(collectible.hoard, Hoard::Artifact);
                assert_eq!(artifact.kind, ARTIFACTS[usize::from(collectible.id)].kind);
                collectible.id
            })
            .collect();
        ids.sort_unstable();
        let rows: Vec<u16> = (0..ARTIFACTS.len() as u16).collect();
        assert_eq!(ids, rows, "one per row");
        let bodies = world
            .query_filtered::<(), With<ArtifactBody>>()
            .iter(world)
            .count();
        let glows = world.query_filtered::<(), With<Glow>>().iter(world).count();
        assert_eq!((bodies, glows), (ARTIFACTS.len(), ARTIFACTS.len()));
        // The glow is in physical units: weighted by the exposure, or 3000
        // nits would read as 3000 times white.
        let glow = world
            .query_filtered::<&MeshMaterial3d<StandardMaterial>, With<Glow>>()
            .iter(world)
            .next()
            .map(|material| material.0.clone())
            .expect("a glow");
        let material = world
            .resource::<Assets<StandardMaterial>>()
            .get(&glow)
            .expect("the glow's material");
        assert_eq!(material.emissive_exposure_weight, 1.0);
    }

    #[test]
    fn the_nearest_scanned_artifact_streams_its_scan() {
        let entity = |index| Entity::from_raw_u32(index).expect("an index");
        let (near, far, plain) = (entity(1), entity(2), entity(3));
        let artifacts = [
            (far, ArtifactKind::SoSo, Vec2::new(30.0, 0.0)),
            (near, ArtifactKind::Empty, Vec2::new(10.0, 0.0)),
            // Nearer still, but its medium model is its full source.
            (plain, ArtifactKind::Sponge, Vec2::new(1.0, 0.0)),
        ];
        let wanted = scan_to_want(Vec2::ZERO, artifacts).expect("a scan in reach");
        assert_eq!(wanted.artifact, near);
        assert_eq!(Some(wanted.scan), ArtifactKind::Empty.scan());
        assert!((wanted.ahead - (10.0 - FULL_RANGE)).abs() < 1e-5);
        // Beyond the upload lead, nothing is asked for.
        let away = Vec2::new(-(FULL_RANGE + UPLOAD_LEAD + 1.0), 0.0);
        assert!(scan_to_want(away, [artifacts[1]]).is_none());
    }

    #[test]
    // The HUD's count is what the claimed set holds: a pickup adds one, a
    // load sets the save's count.
    fn the_count_follows_the_claimed_artifacts() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<Claimed>()
            .init_resource::<ZoneRun>()
            .add_systems(Update, count_artifacts);
        app.world_mut().insert_resource(
            [(Hoard::Artifact, 2), (Hoard::Artifact, 9)]
                .into_iter()
                .collect::<Claimed>(),
        );
        app.update();
        assert_eq!(app.world().resource::<ZoneRun>().artifacts_collected, 2);
        app.world_mut().insert_resource(Claimed::default());
        app.update();
        assert_eq!(app.world().resource::<ZoneRun>().artifacts_collected, 0);
    }

    #[test]
    // A rebake for new footprints may move an artifact to its anomaly's new
    // edge, but each id keeps its kind and the anomaly that bred it: the
    // save's `claimed artifact N` lines stay true.
    fn each_artifact_id_keeps_its_kind_and_source() {
        let digest = ARTIFACTS
            .iter()
            .take(81)
            .fold(0xcbf2_9ce4_8422_2325_u64, |hash, row| {
                [row.kind as u32, row.from.map_or(u32::MAX, u32::from)]
                    .into_iter()
                    .flat_map(u32::to_le_bytes)
                    .fold(hash, |hash, byte| {
                        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
                    })
            });
        assert!(ARTIFACTS.len() >= 81, "the table only grows");
        assert_eq!(
            digest, 0x96DA_ED13_8C04_A327,
            "an artifact id changed its kind or source"
        );
    }

    /// A hash of what, where and from which anomaly each row lies.
    fn placed_digest(rows: &[ArtifactRow]) -> u64 {
        rows.iter().fold(0xcbf2_9ce4_8422_2325_u64, |hash, row| {
            [
                row.kind as u32,
                row.at.x.to_bits(),
                row.at.y.to_bits(),
                row.from.map_or(u32::MAX, u32::from),
            ]
            .into_iter()
            .flat_map(u32::to_le_bytes)
            .fold(hash, |hash, byte| {
                (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
            })
        })
    }

    /// Rows `0..COMMITTED` are the born and loose ones (ids kept since the
    /// artifacts' first bakes); the ones by human leftovers follow them.
    const COMMITTED: usize = 168;

    #[test]
    fn the_committed_artifacts_never_move() {
        assert_eq!(
            placed_digest(&ARTIFACTS[..COMMITTED]),
            0x2118_6342_1927_79C7,
            "the artifact table changed: append, never edit (the save keys by row)"
        );
        // The rows reach every kind of anomaly that breeds and has room.
        let placed = placements(&Inputs::new().terrain);
        let kinds: std::collections::BTreeSet<_> = ARTIFACTS
            .iter()
            .filter_map(|row| row.from)
            .map(|from| format!("{:?}", placed[usize::from(from)].kind))
            .collect();
        assert!(kinds.len() >= 8, "born of {kinds:?}");
    }

    #[test]
    fn three_times_the_loose_ones_lie_by_human_leftovers_after_the_committed_rows() {
        let sited: Vec<usize> = ARTIFACTS
            .iter()
            .enumerate()
            .filter(|(_, row)| row.sited)
            .map(|(id, _)| id)
            .collect();
        assert!(
            sited.len() >= SITED_COUNT,
            "{} by leftovers, {SITED_COUNT} asked",
            sited.len()
        );
        assert!(sited.iter().all(|&id| id >= COMMITTED), "appended");
        assert!(ARTIFACTS[..COMMITTED].iter().all(|row| !row.sited));
        assert!(
            ARTIFACTS[COMMITTED..]
                .iter()
                .all(|row| row.sited && row.from.is_none())
        );
    }

    #[test]
    fn sited_artifacts_are_common_with_a_few_uncommon() {
        let sited = &ARTIFACTS[COMMITTED..];
        assert!(sited.iter().all(|row| SITED.contains(&row.kind)));
        let uncommon = sited
            .iter()
            .filter(|row| row.kind.tier() == Tier::Uncommon)
            .count();
        assert!(
            (1..=sited.len() / 4).contains(&uncommon),
            "{uncommon} uncommon of {}",
            sited.len()
        );
    }

    #[test]
    fn each_sited_artifact_lies_outside_every_anomaly_on_ground_with_room_to_stand() {
        let inputs = Inputs::new();
        let all = footprints(&inputs.terrain);
        let none = Pillars::default();
        for (id, row) in ARTIFACTS.iter().enumerate().skip(COMMITTED) {
            let legal = artifact_ground(&inputs, &all, &none, row.at, None);
            assert!(legal.is_ok(), "artifact {id} at {}: {legal:?}", row.at);
            assert!(
                all.iter()
                    .all(|a| a.edge(&inputs.terrain, row.at) >= FOOTPRINT_GAP),
                "artifact {id} lies in or by a footprint"
            );
            assert!(
                standing_room(&inputs, &all, &none, row.at),
                "artifact {id} has no room to stand within reach"
            );
        }
    }

    #[test]
    fn each_sited_artifact_lies_by_a_leftover_and_apart_from_every_other() {
        let places = anchors();
        for (id, row) in ARTIFACTS.iter().enumerate().skip(COMMITTED) {
            assert!(
                places
                    .iter()
                    .any(|a| a.at.distance(row.at) <= a.near + SITED_REACH + 1.0),
                "artifact {id} at {} lies by nothing",
                row.at
            );
            for (other, them) in ARTIFACTS.iter().enumerate().take(id) {
                let least = if them.sited { SITED_APART } else { APART };
                assert!(
                    row.at.distance(them.at) >= least,
                    "artifacts {other} and {id}"
                );
            }
        }
        // All of the leftovers' kinds get one: sites, wrecks, stashes.
        for kind in [Leftover::Site, Leftover::Wreck, Leftover::Stash] {
            assert!(
                ARTIFACTS[COMMITTED..]
                    .iter()
                    .any(|row| places.iter().any(|a| {
                        a.kind == kind && a.at.distance(row.at) <= a.near + SITED_REACH + 1.0
                    })),
                "none by a {kind:?}"
            );
        }
    }

    #[test]
    // The collider dump is not committed: with a fresh one in the dump folder
    // (`--dump-colliders`), no sited artifact lies in a collider.
    fn no_sited_artifact_lies_in_a_dumped_collider() {
        let dump = crate::dump::out_dir().join("colliders.csv");
        let Ok(csv) = std::fs::read_to_string(&dump) else {
            println!(
                "SKIPPED: no {} (run --dump-colliders, WORLD_DUMP_DIR)",
                dump.display()
            );
            return;
        };
        let pillars = Pillars::read(&csv);
        let terrain = Terrain::new();
        for (id, row) in ARTIFACTS.iter().enumerate().skip(COMMITTED) {
            assert!(
                !pillars.blocks(row.at, terrain.mesh_height_at(row.at)),
                "artifact {id} at {} lies in a collider",
                row.at
            );
        }
    }

    #[test]
    fn a_sited_row_is_not_loose_and_the_standing_room_is_within_reach() {
        assert!(
            ARTIFACTS[0..COMMITTED]
                .iter()
                .filter(|r| r.is_loose())
                .count()
                == LOOSE_COUNT
        );
        assert!(!ArtifactRow::sited(ArtifactKind::Empty, 0.0, 0.0).is_loose());
        assert!(ARTIFACTS[COMMITTED..].iter().all(|row| !row.is_loose()));
        assert!(
            super::super::artifact_bake::ROOM_RADIUS < crate::zone::collect::REACH,
            "a stalker at a room point reaches the artifact"
        );
    }

    #[test]
    fn the_sited_rows_are_pinned() {
        assert_eq!(
            (
                ARTIFACTS.len() - COMMITTED,
                placed_digest(&ARTIFACTS[COMMITTED..])
            ),
            (78, 0xFD1935DA4DB596E9),
            "the rows by human leftovers changed: append, never edit"
        );
    }
}
