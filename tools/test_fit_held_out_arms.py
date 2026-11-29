"""Tests for fit_held_out_arms.py on box figures: arms held out at 0-50 degrees, and hanging.

python3 -m unittest tools/test_fit_held_out_arms.py -v
"""

import math
import sys
import unittest
from pathlib import Path

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent))

import fit_held_out_arms as fit  # noqa: E402

CUBE = np.array([[x, y, z] for x in (-1, 1) for y in (-1, 1) for z in (-1, 1)], float) / 2
CUBE_FACES = np.array([[0, 1, 3], [0, 3, 2], [4, 6, 7], [4, 7, 5], [0, 4, 5], [0, 5, 1],
                       [2, 3, 7], [2, 7, 6], [0, 2, 6], [0, 6, 4], [1, 5, 7], [1, 7, 3]])
SHOULDER = np.array([0.13, 0.0, 0.76])
ARM_LENGTH = 0.38


def box(center, size, droop=0.0):
    """A box, turned about the front axis (y) by `droop` radians: its +x end tips down."""
    c, s = math.cos(droop), math.sin(droop)
    turn = np.array([[c, 0, s], [0, 1, 0], [-s, 0, c]])
    return CUBE * size @ turn.T + center


def figure(droop_degrees, left_droop=None):
    """A 1 m box figure: torso, head, legs, and two arms held out from the shoulders."""
    parts = [box([0, 0, 0.62], [0.26, 0.16, 0.36]), box([0, 0, 0.9], [0.12, 0.12, 0.2]),
             box([0.06, 0, 0.225], [0.09, 0.1, 0.45]), box([-0.06, 0, 0.225], [0.09, 0.1, 0.45])]
    for m, degrees in ((1, droop_degrees if left_droop is None else left_droop), (-1, droop_degrees)):
        a = math.radians(degrees)
        along = np.array([m * math.cos(a), 0, -math.sin(a)])
        root = SHOULDER * [m, 1, 1]
        parts.append(box(root + along * ARM_LENGTH / 2, [ARM_LENGTH, 0.07, 0.07], m * a))
    V = np.vstack(parts)
    F = np.vstack([CUBE_FACES + 8 * i for i in range(len(parts))])
    return V, F


def arm_line(m, degrees):
    a = math.radians(degrees)
    return SHOULDER * [m, 1, 1], np.array([m * math.cos(a), 0, -math.sin(a)])


class HeldOutArms(unittest.TestCase):
    def check_arm(self, joints, m, degrees):
        root, along = arm_line(m, degrees)
        reach = [float((np.array(joints[k]) - root) @ along) for k in fit.JOINTS]
        for name, r in zip(fit.JOINTS, reach):
            p = np.array(joints[name])
            off_axis = np.linalg.norm(p - root - along * r)
            self.assertLess(off_axis, 0.02, f'{name} {p} lies off the arm')
        self.assertEqual(reach, sorted(reach), 'joints run shoulder to hand')
        self.assertLess(abs(reach[0]), 0.06, 'the shoulder sits at the arm root')
        self.assertAlmostEqual(reach[3], ARM_LENGTH, delta=0.05)

    def test_a_pose_joints_follow_each_arm(self):
        for degrees in (0, 25, 50):
            with self.subTest(degrees=degrees):
                joints = fit.fit_arms(*figure(degrees))
                self.check_arm(joints['L'], 1, degrees)
                self.check_arm(joints['R'], -1, degrees)

    def test_each_side_is_fitted_on_its_own(self):
        joints = fit.fit_arms(*figure(40, left_droop=15))
        self.check_arm(joints['L'], 1, 15)
        self.check_arm(joints['R'], -1, 40)

    def test_shoulder_stays_off_the_spine(self):
        joints = fit.fit_arms(*figure(0))
        self.assertGreaterEqual(joints['L']['shoulder'][0], fit.SHOULDER_MIN_X - 1e-6)

    def test_hanging_arms_are_refused(self):
        V, F = figure(90)
        with self.assertRaises(ValueError):
            fit.fit_arms(V, F)


if __name__ == '__main__':
    unittest.main()
