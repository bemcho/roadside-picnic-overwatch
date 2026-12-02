"""Check the player GLB's planted stance without rendering.

Run: python3 -m unittest tools/test_stalker_gait.py -v
Set STALKER_TEST_GLB to inspect an uncompressed rebuild before shipping it.
"""

import math
import os
import sys
import unittest
from pathlib import Path

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent))
from split_scan_meshes import read_accessor, read_glb  # noqa: E402


ROOT = Path(__file__).resolve().parents[1]
SOLDIER = ROOT / "assets/models/soldier/uhd/soldier_rigged.glb"


def local_matrix(node, animation, frame):
    def value(key, fallback):
        samples = animation.get(key)
        return samples[frame] if samples is not None else node.get(key, fallback)

    translation = value("translation", [0, 0, 0])
    rotation = value("rotation", [0, 0, 0, 1])
    scale = value("scale", [1, 1, 1])
    x, y, z, w = rotation
    result = np.eye(4)
    result[:3, :3] = [
        [1 - 2 * (y * y + z * z), 2 * (x * y - z * w), 2 * (x * z + y * w)],
        [2 * (x * y + z * w), 1 - 2 * (x * x + z * z), 2 * (y * z - x * w)],
        [2 * (x * z - y * w), 2 * (y * z + x * w), 1 - 2 * (x * x + y * y)],
    ]
    result[:3, :3] *= scale
    result[:3, 3] = translation
    return result


class PlayerStanceTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.gltf, binary = read_glb(Path(os.environ.get("STALKER_TEST_GLB", SOLDIER)))
        cls.nodes = cls.gltf["nodes"]
        cls.parents = {
            child: parent
            for parent, node in enumerate(cls.nodes)
            for child in node.get("children", [])
        }
        cls.bones = {node.get("name"): index for index, node in enumerate(cls.nodes)}
        cls.animations = {}
        for animation in cls.gltf["animations"]:
            channels = {}
            for channel in animation["channels"]:
                sampler = animation["samplers"][channel["sampler"]]
                target = channel["target"]
                channels.setdefault(target["node"], {})[target["path"]] = read_accessor(
                    cls.gltf, binary, sampler["output"]
                )
            cls.animations[animation["name"]] = channels

    def foot_pose(self, clip, side, frame):
        node = self.bones[f"foot.{side}"]
        chain = []
        while True:
            chain.append(node)
            if node not in self.parents:
                break
            node = self.parents[node]
        result = np.eye(4)
        for node in reversed(chain):
            channels = self.animations[clip].get(node, {})
            # Unanimated transforms have just one entry.
            if channels:
                result = result @ local_matrix(self.nodes[node], channels, frame)
            else:
                result = result @ local_matrix(self.nodes[node], {}, 0)
        result[:3, 3] *= 1.84
        result[:3, :3] /= np.linalg.norm(result[:3, :3], axis=0)
        return result

    def test_walk_and_run_stance_follow_accepted_ground_travel(self):
        for clip, frames, first, last, distance in (
            ("Walk", 30, 0.30, 0.70, 1.5),
            ("Run", 20, 0.40, 0.60, 2.7),
        ):
            for side, offset in (("L", 0), ("R", frames // 2)):
                with self.subTest(clip=clip, side=side):
                    samples = []
                    for step in range(math.ceil(first * frames), math.floor(last * frames) + 1):
                        frame = (step - offset) % frames
                        pose = self.foot_pose(clip, side, frame)
                        point = pose[:3, 3]
                        samples.append((point[2] + distance * step / frames, point[1]))
                    planted = np.asarray(samples)
                    self.assertLess(float(np.ptp(planted[:, 0])), 0.035, "foot slides")
                    self.assertLess(float(np.ptp(planted[:, 1])), 0.025, "foot lifts in stance")

    def test_planted_walk_and_run_feet_keep_their_orientation(self):
        for clip, frames, first, last in (("Walk", 30, 0.30, 0.70), ("Run", 20, 0.40, 0.60)):
            for side, offset in (("L", 0), ("R", frames // 2)):
                with self.subTest(clip=clip, side=side):
                    rotations = [
                        self.foot_pose(clip, side, (step - offset) % frames)[:3, :3]
                        for step in range(math.ceil(first * frames), math.floor(last * frames) + 1)
                    ]
                    for rotation in rotations[1:]:
                        cosine = (np.trace(rotations[0].T @ rotation) - 1) / 2
                        angle = math.acos(float(np.clip(cosine, -1, 1)))
                        self.assertLess(angle, 0.06, "planted foot twists")

    def test_walk_and_run_do_not_drop_the_pelvis_excessively(self):
        hip = self.bones["hips"]
        for clip in ("Walk", "Run"):
            with self.subTest(clip=clip):
                height = self.animations[clip][hip]["translation"][:, 1] * 1.84
                self.assertLess(float(np.ptp(height)), 0.18, "pelvis collapses during the stride")
                self.assertLess(float(np.max(np.abs(np.diff(height)))), 0.07, "pelvis pops between keys")


if __name__ == "__main__":
    unittest.main()
