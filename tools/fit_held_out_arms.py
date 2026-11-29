"""Fit the arm joints of a scan whose arms are held out from the body (an A-pose or T-pose).

rig_stalker.py's slice fit reads arms that hang against the body; arms held out at an angle
cross its slices and its joints land in the air. This fit reads the arm from the front
silhouette instead, where an arm held out is a thin limb standing clear of the thick torso:

1. Rasterize the triangles seen from the front (x, z) into a solid image.
2. Open it with a disk wider than any arm: what survives is the torso, head and hips (the
   core); the limb the opening removed on the character's side, above the knees, reaching
   furthest out, is that arm. Arms hanging against the body leave no such limb (ValueError).
3. Walk the arm pixel by pixel from where it meets the core (the junction) out to the
   fingertips; the centroids of equal-distance bands trace the arm's centerline.
4. The shoulder sits on the upper arm's axis, 1.5 arm radii inside the junction, but no
   nearer the spine than 0.10 of the height (a near-horizontal arm already meets the core
   at the shoulder). Elbow, wrist and hand end sit at 0.38, 0.73 and 0.93 of the way from
   the shoulder to the fingertips.
5. Each joint's depth (y) is midway between the front and back surfaces through it.

On the eight Borscht people (Tripo A-poses from straight out to 25 degrees off the body)
this lands 0.021-0.026 of the height from joints read by hand off front renders on average,
at most 0.054 (Red's shoulder); it also reads Ernest's right arm, held higher than his left,
which the hand-read files had mirrored from the left. Tests: tools/test_fit_held_out_arms.py. Pure numpy (Blender's Python has no scipy); coordinates are rig_stalker's:
Z up, front -Y, the character's left +X.
"""

import numpy as np

PIXEL = 0.004  # silhouette pixel, in heights
OPENING = 0.08  # disk radius of the opening, in heights: wider than an arm, narrower than a torso
SHOULDER_DEPTH = 1.5  # arm radii from the junction in to the shoulder
SHOULDER_MIN_X = 0.10  # in heights from the spine
FRACTIONS = (0.38, 0.73, 0.93)  # elbow, wrist, hand end, along shoulder -> fingertips
JOINTS = ('shoulder', 'elbow', 'wrist', 'hand_end')
ABOVE_LEGS = 0.35  # in heights: held-out hands end above the knees, legs below are not arms
MIN_REACH = 0.15  # junction to fingertips, in heights: held-out arms reach 0.26-0.36


def shift(img, dx, dz):
    """img moved by (dx, dz) pixels, padded with False."""
    out = np.zeros_like(img)
    w, h = img.shape
    out[max(dx, 0):w + min(dx, 0), max(dz, 0):h + min(dz, 0)] = \
        img[max(-dx, 0):w + min(-dx, 0), max(-dz, 0):h + min(-dz, 0)]
    return out


def disk(radius):
    r = int(radius)
    return [(i, j) for i in range(-r, r + 1) for j in range(-r, r + 1) if i * i + j * j <= radius * radius]


def dilate(img, offsets):
    out = img.copy()
    for i, j in offsets:
        out |= shift(img, i, j)
    return out


def erode(img, offsets):
    out = img.copy()
    for i, j in offsets:
        out &= shift(img, i, j)
    return out


SQUARE = disk(1.5)  # the 3x3 neighbourhood


def flood(seed, allowed):
    """Pixels of `allowed` connected to `seed`, with each one's step count from it (-1 elsewhere)."""
    steps = np.full(seed.shape, -1)
    front = seed & allowed
    reached = front.copy()
    steps[front] = 0
    k = 0
    while front.any():
        k += 1
        front = dilate(front, SQUARE) & allowed & ~reached
        steps[front] = k
        reached |= front
    return reached, steps


def front_silhouette(V, F, H):
    """Solid front (x, z) image of the triangles, axis 0 along x and axis 1 along z, and the
    pixel offset of its corner."""
    P = V[:, [0, 2]] / H / PIXEL
    off = np.floor(P.min(0)).astype(int) - 3
    P -= off
    img = np.zeros(np.ceil(P.max(0)).astype(int) + 4, bool)
    for a, b, c in P[F]:
        det = (b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])
        if abs(det) < 1e-12:
            continue
        lo = np.floor(np.minimum(np.minimum(a, b), c)).astype(int)
        hi = np.ceil(np.maximum(np.maximum(a, b), c)).astype(int) + 1
        gx, gz = np.mgrid[lo[0]:hi[0], lo[1]:hi[1]]
        qx, qz = gx.ravel() + 0.5, gz.ravel() + 0.5
        l1 = ((qx - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (qz - a[1])) / det
        l2 = ((b[0] - a[0]) * (qz - a[1]) - (qx - a[0]) * (b[1] - a[1])) / det
        inside = (l1 >= -0.05) & (l2 >= -0.05) & (l1 + l2 <= 1.05)
        img[gx.ravel()[inside], gz.ravel()[inside]] = True
    img = erode(dilate(img, SQUARE), SQUARE)  # close pinholes between triangles
    border = np.zeros_like(img)
    border[[0, -1], :] = border[:, [0, -1]] = True
    outside, _ = flood(border & ~img, ~img)
    return ~outside, off  # holes filled


def arm_centerline(img, off):
    """The left arm's centerline in heights (junction first, fingertips last) and its radius."""
    core = dilate(erode(img, disk(OPENING / PIXEL)), disk(OPENING / PIXEL)) & img
    core = dilate(core, SQUARE) & img
    xs = (np.arange(img.shape[0]) + off[0] + 0.5) * PIXEL
    zs = (np.arange(img.shape[1]) + off[1] + 0.5) * PIXEL
    limbs = img & ~core & (xs[:, None] > 0) & (zs[None, :] > ABOVE_LEGS)
    if not limbs.any():
        raise ValueError('no limb stands clear of the body on the left')
    tip = np.zeros_like(img)
    tip[np.unravel_index(np.argmax(np.where(limbs, xs[:, None], -np.inf)), img.shape)] = True
    arm, _ = flood(tip, limbs)  # the limb reaching furthest out
    junction = arm & dilate(core, SQUARE + [(2 * i, 2 * j) for i, j in SQUARE])
    _, steps = flood(junction, arm)
    line = []
    for k in range(0, steps.max() + 1, 2):
        band = (steps >= k) & (steps < k + 2)
        if band.any():
            line.append((np.argwhere(band).mean(0) + off + 0.5) * PIXEL)
    line = np.array(line)
    if np.linalg.norm(np.diff(line, axis=0), axis=1).sum() < MIN_REACH:
        raise ValueError('no arm stands clear of the body: the arms hang (use the slice fit)')
    return line, arm_radius(img, off, line)


def arm_radius(img, off, line):
    """Median half-thickness of the upper arm (10-25 % along the centerline), across its axis."""
    def inside(p):
        i, j = np.floor(p / PIXEL - off).astype(int)
        return 0 <= i < img.shape[0] and 0 <= j < img.shape[1] and img[i, j]

    across = np.array([-axis_of(line)[1], axis_of(line)[0]])
    widths = []
    for c in line[len(line) // 10:len(line) // 4 + 1]:
        a = b = 0.0
        while inside(c + (a + PIXEL / 2) * across):
            a += PIXEL / 2
        while inside(c - (b + PIXEL / 2) * across):
            b += PIXEL / 2
        widths.append((a + b) / 2)
    return float(np.median(widths))


def axis_of(line):
    """Unit direction of the upper arm: junction to a fifth of the way out."""
    u = line[max(2, len(line) // 5)] - line[0]
    return u / np.linalg.norm(u)


def depth_at(V, F, H, p):
    """Middle y (in heights) between the front- and backmost surfaces through the front-view
    point p: the y of every triangle that covers p there."""
    T = V[F] / H
    a, b, c = T[:, 0], T[:, 1], T[:, 2]
    det = (b[:, 0] - a[:, 0]) * (c[:, 2] - a[:, 2]) - (c[:, 0] - a[:, 0]) * (b[:, 2] - a[:, 2])
    ok = np.abs(det) > 1e-12
    det = np.where(ok, det, 1)
    l1 = ((p[0] - a[:, 0]) * (c[:, 2] - a[:, 2]) - (c[:, 0] - a[:, 0]) * (p[1] - a[:, 2])) / det
    l2 = ((b[:, 0] - a[:, 0]) * (p[1] - a[:, 2]) - (p[0] - a[:, 0]) * (b[:, 2] - a[:, 2])) / det
    cover = ok & (l1 >= 0) & (l2 >= 0) & (l1 + l2 <= 1)
    if not cover.any():  # p just off the mesh: the nearest vertex
        return float(T.reshape(-1, 3)[np.argmin(np.linalg.norm(T.reshape(-1, 3)[:, [0, 2]] - p, axis=1)), 1])
    y = (a[:, 1] + l1 * (b[:, 1] - a[:, 1]) + l2 * (c[:, 1] - a[:, 1]))[cover]
    return (y.min() + y.max()) / 2


def fit_left_arm(V, F, H):
    """Joints of the left (+X) arm as {name: [x, y, z]} in fractions of the height."""
    img, off = front_silhouette(V, F, H)
    line, radius = arm_centerline(img, off)
    u = axis_of(line)
    shoulder = line[0] - SHOULDER_DEPTH * radius * u
    if shoulder[0] < SHOULDER_MIN_X:
        # Back out along the axis to the minimum (or to the junction, if that is already nearer).
        shoulder = line[0] - u * max(0.0, (line[0][0] - SHOULDER_MIN_X) / u[0]) if u[0] > 1e-3 else line[0]
    chain = np.vstack([shoulder, line])
    s = np.r_[0, np.cumsum(np.linalg.norm(np.diff(chain, axis=0), axis=1))]
    points = [shoulder] + [np.array([np.interp(f * s[-1], s, chain[:, k]) for k in (0, 1)]) for f in FRACTIONS]
    return {name: [float(p[0]), float(depth_at(V, F, H, p)), float(p[1])] for name, p in zip(JOINTS, points)}


def fit_arms(V, F):
    """Both arms' joints, {'L': ..., 'R': ...}, in fractions of the height (rig_stalker's --joints
    format). The right arm is fitted on the mirrored mesh, so the two need not be symmetric."""
    H = V[:, 2].max()
    left = fit_left_arm(V, F, H)
    right = fit_left_arm(V * np.array([-1, 1, 1]), F[:, ::-1], H)
    return {'L': left, 'R': {k: [-x, y, z] for k, (x, y, z) in right.items()}}
