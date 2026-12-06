// Initially extracted from the saturation CSV, not a bake_dressing run.
// Re-extracted with python3 -B - <saturation dressing.csv> (Fix round 1 report).
// Future combined regeneration: bake_dressing. Do not hand-edit.

use super::{Kind, ParticleRow};

pub(in crate::world::dressing) const SOURCE: &str = "DressingLab source 590351485d38a4f082c8382069144bedc7fb9dee-dirty seed 1 iterations 120000";
#[cfg(test)]
pub(in crate::world::dressing) const DIGEST: u64 = 0xa7f79f2212dc2b69;

pub(in crate::world::dressing) const PARTICLES: [ParticleRow; 47] = [
    ParticleRow::new(Kind::Leaves, 564.279, -162.574),
    ParticleRow::new(Kind::Leaves, 507.213, -267.52),
    ParticleRow::new(Kind::Leaves, 243.668, -301.977),
    ParticleRow::new(Kind::Leaves, 80.446, -175.678),
    ParticleRow::new(Kind::Leaves, 58.861, -269.859),
    ParticleRow::new(Kind::Leaves, 677.908, -306.23),
    ParticleRow::new(Kind::Leaves, -1258.778, -310.506),
    ParticleRow::new(Kind::Leaves, -1233.552, 1082.175),
    ParticleRow::new(Kind::Leaves, -1215.365, 381.758),
    ParticleRow::new(Kind::Leaves, -1211.354, 456.931),
    ParticleRow::new(Kind::Leaves, -1167.387, 1203.19),
    ParticleRow::new(Kind::Leaves, -1112.052, -1450.49),
    ParticleRow::new(Kind::Leaves, -1059.965, 42.631),
    ParticleRow::new(Kind::Leaves, -1000.83, 277.033),
    ParticleRow::new(Kind::Leaves, -970.664, -91.08),
    ParticleRow::new(Kind::Leaves, -901.118, 950.271),
    ParticleRow::new(Kind::Leaves, -817.977, 941.705),
    ParticleRow::new(Kind::Leaves, -796.154, 666.73),
    ParticleRow::new(Kind::Leaves, -765.751, -801.388),
    ParticleRow::new(Kind::Leaves, -629.3, 1320.137),
    ParticleRow::new(Kind::Leaves, -579.463, 640.22),
    ParticleRow::new(Kind::Leaves, -478.854, 1468.911),
    ParticleRow::new(Kind::Leaves, -316.517, 838.029),
    ParticleRow::new(Kind::Leaves, -292.415, -186.128),
    ParticleRow::new(Kind::Leaves, -188.02, -1153.763),
    ParticleRow::new(Kind::Leaves, -196.923, 893.136),
    ParticleRow::new(Kind::Leaves, -111.742, -817.997),
    ParticleRow::new(Kind::Leaves, -41.901, 321.074),
    ParticleRow::new(Kind::Leaves, 73.394, 1155.312),
    ParticleRow::new(Kind::Leaves, 121.339, 672.394),
    ParticleRow::new(Kind::Leaves, 221.134, -1252.42),
    ParticleRow::new(Kind::Leaves, 209.94, -969.726),
    ParticleRow::new(Kind::Leaves, 386.122, -163.562),
    ParticleRow::new(Kind::Leaves, 402.814, -852.542),
    ParticleRow::new(Kind::Leaves, 447.73, -1329.668),
    ParticleRow::new(Kind::Leaves, 456.154, 543.531),
    ParticleRow::new(Kind::Leaves, 568.815, -734.86),
    ParticleRow::new(Kind::Leaves, 628.868, -1239.906),
    ParticleRow::new(Kind::Leaves, 632.234, 448.484),
    ParticleRow::new(Kind::Leaves, -1161.106, 244.422),
    ParticleRow::new(Kind::Flies, 429.481, -256.655),
    ParticleRow::new(Kind::Flies, 73.273, 40.814),
    ParticleRow::new(Kind::Flies, -1236.742, 87.855),
    ParticleRow::new(Kind::Flies, -743.761, 1080.541),
    ParticleRow::new(Kind::Flies, 68.35, -624.585),
    ParticleRow::new(Kind::Flies, 175.112, -1016.513),
    ParticleRow::new(Kind::Flies, 291.83, -1407.408),
];
