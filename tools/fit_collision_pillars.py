"""Fit every non-rock collision pillar file to its model, from the unfitted files.

Rocks are fitted by `trim_tree_base.py --fit` (see their files' second lines); this
runs `sample_landmark_ground.py --fit` over the sites, Harmont, vehicles, wrecks and
props, so each file reproduces from its unfitted self (`BASE`, the commit before the
fit) and the model:

    python3 tools/fit_collision_pillars.py [name ...]     # all, or the named files
    python3 tools/fit_collision_pillars.py --audit metrics.json   # pin a ColliderLab run

The tolerance is `REACH` metres past the model at the largest scale the solid is placed
at (so a body stops within `REACH` of the visible model; `SMALL_REACH` for the small
ones); the body band is a stalker's
1.8 m at the nominal scale. A diorama (a site with a `_ground.rs` relief file, ground
`none`) is only clipped, never patched, and its ground file is left alone. ColliderLab's
`colliderfit.jl` (julia-tools skill) measures the result; `fit/game.toml` there holds the
same model, scale and ground per solid. `--audit` writes that run's `metrics.json` as
`doc/collider-fit-audit.csv` (solid, pillar file's FNV-1a hash, the worst metres off the
model, the share of the pillar footprint off it), which `collision::tests` checks against
the files and the offender bounds.
"""

import json
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BASE = "f3296e6"
REACH = 0.15  # metres a disc may stand off the model, at the largest scale
SMALL = 8.0  # largest scale up to which a solid is small enough for ...
DIORAMA_REACH = 0.2  # a diorama rasterises a whole slab: a finer grid than this runs out of RAM
SMALL_REACH = 0.1  # ... this reach: a wider margin is over a tenth of its footprint
BODY = 1.8
NUDGE = 2e-5  # model units on the band's top: a written bottom lands above it, never on it

# (pillar file, GLB under assets/models, grid cell, nominal scale, largest scale,
#  ground: model units, "mesh" (lowest vertex) or "none", node)
FITS = [
    ('armored_vehicle.rs', 'vehicles/medium/armored_vehicle.glb', 0.03, 5.2, 5.2, 'mesh', None),
    ('rescue_helicopter.rs', 'vehicles/medium/rescue_helicopter.glb', 0.04, 22.0, 22.0, 'mesh', 'Body'),
    ('vehicle_train.rs', 'vehicles/medium/vehicle-train.glb', 0.03, 40.0, 40.0, 'mesh', None),
    ('vehicle_crawler.rs', 'vehicles/medium/vehicle-crawler.glb', 0.03, 8.0, 8.0, 'mesh', None),
    ('vehicle_quarry.rs', 'vehicles/medium/vehicle-quarry.glb', 0.03, 9.0, 9.0, 'mesh', None),
    ('vehicle_sedan.rs', 'vehicles/medium/vehicle-sedan.glb', 0.03, 6.0, 6.0, 'mesh', None),
    ('zone_sedan.rs', 'vehicles/medium/vehicle-sedan.glb', 0.09, 6.0, 6.0, 'mesh', None),
    ('zone_station_wagon.rs', 'zone/medium/station_wagon.glb', 0.5, 1.0, 1.0, 'mesh', None),
    ('zone_quarry_truck.rs', 'vehicles/medium/vehicle-quarry.glb', 0.09, 9.0, 9.0, 'mesh', None),
    ('zone_crawler.rs', 'vehicles/medium/vehicle-crawler.glb', 0.08, 8.0, 8.0, 'mesh', None),
    ('zone_galosh.rs', 'vehicles/medium/galosh.glb', 0.08, 7.0, 7.0, 'mesh', None),
    ('zone_discdrone.rs', 'mutants/medium/discdrone.glb', 0.2, 2.6, 2.6, 'mesh', None),
    ('zone_clawdrone.rs', 'mutants/medium/clawdrone.glb', 0.25, 2.0, 2.0, 'mesh', None),
    ('zone_boxcar.rs', 'zone/medium/boxcar.glb', 0.7, 1.0, 1.0, 'mesh', None),
    ('zone_tanker.rs', 'zone/medium/tanker.glb', 0.7, 1.0, 1.0, 'mesh', None),
    ('zone_tank_wagon.rs', 'zone/medium/tank_wagon.glb', 0.7, 1.0, 1.0, 'mesh', None),
    ('zone_flatbed.rs', 'zone/medium/flatbed.glb', 0.7, 1.0, 1.0, 'mesh', None),
    ('zone_bogie_wreck.rs', 'zone/medium/bogie_wreck.glb', 0.7, 1.0, 1.0, 'mesh', None),
    ('warehouse.rs', 'zone/medium/warehouse.glb', 0.03, 30.0, 30.0, 'mesh', None),
    ('zone_hydraulic_lift.rs', 'zone/medium/hydraulic_lift.glb', 0.4, 1.0, 1.0, 'mesh', None),
    ('zone_table_clutter.rs', 'zone/medium/table_clutter.glb', 0.4, 1.0, 1.0, 'mesh', None),
    ('zone_pylon.rs', 'zone/medium/pylon.glb', 1.0, 1.0, 1.0, 'mesh', None),
    ('zone_toppled_pylon.rs', 'zone/medium/toppled_pylon.glb', 1.0, 1.0, 1.0, 'mesh', None),
    ('zone_watchtower.rs', 'zone/medium/watchtower.glb', 0.6, 1.0, 1.0, 'mesh', None),
    ('zone_acoustic_pole.rs', 'zone/medium/acoustic_pole.glb', 0.2, 1.0, 1.0, 'mesh', None),
    ('zone_motion_pole.rs', 'zone/medium/motion_pole.glb', 0.2, 1.0, 1.0, 'mesh', None),
    ('zone_hollow_stump.rs', 'swamp/uhd/swamp_76.glb', 0.012, 30.0, 30.0, 'mesh', None),
    ('vegetation_dead_forest.rs', 'vegetation/medium/dead_forest.glb', 0.03, 13.0, 15.0, 0.0, None),
    ('vegetation_overgrowth.rs', 'vegetation/medium/overgrowth.glb', 0.03, 13.0, 15.0, 0.0, None),
    ('vegetation_mud_bog.rs', 'vegetation/medium/mud_bog.glb', 0.03, 13.0, 15.0, 0.0, None),
    ('vegetation_slime_ditch.rs', 'vegetation/medium/slime_ditch.glb', 0.03, 13.0, 15.0, 0.0, None),
    ('uhd_checkpoint.rs', 'sites/uhd/site-checkpoint.glb', 0.03, 11.0, 11.0, -0.41, None),
    ('harmont_05.rs', 'harmont/uhd/harmont_05.glb', 0.006, 170.0, 170.0, 'mesh', None),
    ('harmont_06.rs', 'harmont/uhd/harmont_06.glb', 0.006, 170.0, 170.0, 'mesh', None),
    ('harmont_08.rs', 'harmont/uhd/harmont_08.glb', 0.006, 170.0, 170.0, 'mesh', None),
    ('harmont_09.rs', 'harmont/uhd/harmont_09.glb', 0.006, 170.0, 170.0, 'mesh', None),
    ('harmont_10.rs', 'harmont/uhd/harmont_10.glb', 0.006, 170.0, 170.0, 'mesh', None),
    ('harmont_11.rs', 'harmont/uhd/harmont_11.glb', 0.006, 170.0, 170.0, 'mesh', None),
    ('harmont_12.rs', 'harmont/uhd/harmont_12.glb', 0.006, 170.0, 170.0, 'mesh', None),
    ('harmont_14.rs', 'harmont/uhd/harmont_14.glb', 0.006, 170.0, 170.0, 'mesh', None),
    ('harmont_15.rs', 'harmont/uhd/harmont_15.glb', 0.006, 170.0, 170.0, 'mesh', None),
    ('harmont_16.rs', 'harmont/uhd/harmont_16.glb', 0.006, 170.0, 170.0, 'mesh', None),
    ('harmont_17.rs', 'harmont/uhd/harmont_17.glb', 0.006, 170.0, 170.0, 'mesh', None),
    ('harmont_18.rs', 'harmont/uhd/harmont_18.glb', 0.006, 170.0, 170.0, 'mesh', None),
    ('harmont_19.rs', 'harmont/uhd/harmont_19.glb', 0.006, 170.0, 170.0, 'mesh', None),
    ('harmont_20.rs', 'harmont/uhd/harmont_20.glb', 0.006, 170.0, 170.0, 'mesh', None),
    ('harmont_22.rs', 'harmont/uhd/harmont_22.glb', 0.006, 170.0, 170.0, 'mesh', None),
    ('harmont_24.rs', 'harmont/uhd/harmont_24.glb', 0.006, 170.0, 170.0, 'mesh', None),
    ('harmont_27.rs', 'harmont/uhd/harmont_27.glb', 0.006, 170.0, 170.0, 'mesh', None),
    ('uhd_institute.rs', 'landmarks/uhd/institute.glb', 0.03, 46.0, 46.0, 0.0, None),
    ('uhd_tavern_harmont.rs', 'landmarks/uhd/tavern-harmont.glb', 0.03, 22.0, 22.0, -0.205, None),
    ('uhd_bar_borscht.rs', 'landmarks/uhd/bar-borscht.glb', 0.03, 32.0, 32.0, -0.19, None),
    ('uhd_plague_quarter.rs', 'landmarks/uhd/landmark-plague-quarter.glb', 0.03, 36.0, 36.0, 'none', None),
    ('uhd_suburban_house.rs', 'sites/uhd/site-plague-quarter.glb', 0.03, 15.0, 15.0, -0.28, None),
    ('uhd_schoolhouse.rs', 'sites/uhd/site-schoolhouse.glb', 0.03, 18.0, 18.0, -0.25, None),
    ('uhd_cemetery.rs', 'sites/uhd/site-cemetery.glb', 0.03, 8.0, 8.0, 0.07, None),
    ('uhd_abandoned_suburbs.rs', 'landmarks/uhd/landmark-abandoned-suburbs.glb', 0.01067, 140.0, 140.0, 'none', None),
    ('uhd_old_factory.rs', 'landmarks/uhd/landmark-old-factory.glb', 0.03, 50.0, 50.0, -0.25, None),
    ('uhd_brick_factory.rs', 'sites/uhd/site-brick-factory.glb', 0.03, 40.0, 40.0, -0.37, None),
    ('uhd_silos.rs', 'sites/uhd/site-silos.glb', 0.03, 21.0, 21.0, -0.485, None),
    ('uhd_substation.rs', 'sites/uhd/site-substation.glb', 0.03, 15.5, 15.5, -0.475, None),
    ('uhd_landmark_substation.rs', 'landmarks/uhd/landmark-substation.glb', 0.03, 20.0, 20.0, -0.445, None),
    ('uhd_highway.rs', 'landmarks/uhd/landmark-highway.glb', 0.025, 60.0, 60.0, 'none', None),
    ('uhd_landmark_garage.rs', 'landmarks/uhd/landmark-garage.glb', 0.03, 30.0, 30.0, -0.24, None),
    ('uhd_garage.rs', 'sites/uhd/site-garage.glb', 0.03, 17.0, 17.0, -0.16, None),
    ('uhd_railway_embankment.rs', 'sites/uhd/site-railway-embankment.glb', 0.03, 30.0, 30.0, 'none', None),
    ('uhd_roundhouse.rs', 'landmarks/uhd/landmark-roundhouse.glb', 0.03, 18.0, 18.0, -0.18, None),
    ('uhd_marsh.rs', 'landmarks/uhd/landmark-marsh.glb', 0.03, 45.0, 45.0, 'none', None),
    ('uhd_swamp.rs', 'landmarks/uhd/swamp.glb', 0.03, 25.0, 25.0, 'none', None),
    ('uhd_ridge.rs', 'landmarks/uhd/landmark-ridge.glb', 0.01067, 140.0, 140.0, 'none', None),
    ('uhd_crater_amphitheater.rs', 'landmarks/uhd/landmark-crater-amphitheater.glb', 0.0167, 90.0, 90.0, 'none', None),
    ('uhd_quarry_pit.rs', 'landmarks/uhd/landmark-quarry-pit.glb', 0.0137, 110.0, 110.0, 'none', None),
    ('uhd_core.rs', 'landmarks/uhd/landmark-core.glb', 0.0125, 120.0, 120.0, 'none', None),
]


WIDEN = {"uhd_tavern_harmont.rs": 2.0}  # The Borscht is stretched 2x in x (world/sites.rs `widened`)


def reach(largest, ground):
    if ground == "none":
        return DIORAMA_REACH
    return REACH if largest > SMALL else SMALL_REACH


def command(file, glb, cell, scale, largest, ground, node, base):
    path = ROOT / "src/world/pillars" / file
    args = [
        "python3", str(ROOT / "tools/sample_landmark_ground.py"),
        str(ROOT / "assets/models" / glb), str(path),
        "--from-pillars", str(base), "--cell", f"{cell:g}", "--fit", f"{reach(largest, ground) / largest:.4f}",
    ]
    if ground == "none":
        args.append("--no-patch")
    else:
        args += ["--ground", str(ground), "--band", f"{BODY / scale + NUDGE:.6f}"]
    if node:
        args += ["--only", node]
    if file in WIDEN:
        args += ["--widen", str(WIDEN[file])]
    return args


def fnv1a(path):
    """The hash `collision::tests` computes: FNV-1a over the bytes, blind to CR."""
    state = 0xCBF29CE484222325
    for byte in path.read_bytes():
        if byte != 0x0D:
            state = ((state ^ byte) * 0x100000001B3) & 0xFFFFFFFFFFFFFFFF
    return state


def write_audit(metrics):
    rows = ["solid,pillars,hash,worst_m,off_footprint"]
    for solid in sorted(json.loads(Path(metrics).read_text())["solids"], key=lambda s: s["name"]):
        if not (ROOT / str(solid["pillars_file"])).is_file() or solid["worst"] is None:
            continue
        digest = fnv1a(ROOT / solid["pillars_file"])
        rows.append(
            f'{solid["name"]},{solid["pillars_file"]},{digest:016x},'
            f'{solid["worst"]:.3f},{solid["overshoot_fraction"]:.3f}'
        )
    (ROOT / "doc/collider-fit-audit.csv").write_text("\n".join(rows) + "\n")
    print(f"{len(rows) - 1} solids")


def main():
    if sys.argv[1:2] == ["--audit"]:
        return write_audit(sys.argv[2])
    wanted = set(sys.argv[1:])
    with tempfile.TemporaryDirectory() as scratch:
        for fit in FITS:
            if wanted and fit[0] not in wanted and fit[0][:-3] not in wanted:
                continue
            base = Path(scratch) / fit[0]
            unfitted = subprocess.run(
                ["git", "show", f"{BASE}:src/world/pillars/{fit[0]}"],
                cwd=ROOT, check=True, capture_output=True, text=True,
            ).stdout
            base.write_text(unfitted)
            print(fit[0], end=" ", flush=True)
            subprocess.run(command(*fit, base), cwd=ROOT, check=True)


if __name__ == "__main__":
    main()
