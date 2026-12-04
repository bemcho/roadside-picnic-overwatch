"""Error-bounded collision pillars: clip a column grid's discs to the model.

The pillar generators (`trim_tree_base.py`, `sample_landmark_ground.py`) bin
the model's surface into upright columns and stand a disc of 0.6 cells at the
middle of every column the surface touches. Where the surface only grazes a
column, that disc reaches up to 1.1 cells past it (1.3 at a corner): a rock
sampled at 0.2 units and placed at 15 m per unit keeps a body 3 m off the
visible stone (ColliderLab's fit, `colliderfit.jl`, measures it).

`fit_pillars` keeps the grid (each pillar's top still follows the surface, so
climbing is unchanged) and bounds the overshoot instead:

1. the model's plan footprint is rasterised at a quarter of `tolerance` from a
   dense surface sample, closed shells filled;
2. every pillar's radius is clipped to its centre's distance from the
   footprint's outline plus `tolerance`, so no disc stands more than
   `tolerance` off the model; a pillar left thinner than half `tolerance` is
   dropped;
3. footprint deeper than `tolerance` that no disc covers any more is patched
   greedily (with `keep_open`, only what the clipping uncovered: footprint the
   original discs never covered, such as a courtyard, stays open): a disc at the deepest uncovered point, as wide as its depth plus
   `tolerance` (at most the grid's 0.6 cells), spanning the surface heights
   under it.

Given the land's height and a walking body's band above it, the discs that
stand in the band are clipped to the model's section there instead, and the
patches outside it start at the band's top (`fit_pillars`).

Numpy only, so Blender's Python runs it too. Coordinates are glTF model
units: samples are (x, y up, z) rows, pillars (x, z, radius, bottom, top).
"""

import numpy as np

try:  # an exact nearest-neighbour search where scipy is there (not in Blender)
    from scipy.spatial import cKDTree
except ImportError:
    cKDTree = None


def surface_samples(corners, spacing):
    """Points over every triangle (`corners`: m x 3 x 3) no farther apart than
    `spacing`: the corners, and a barycentric lattice over wider triangles."""
    corners = np.asarray(corners, dtype=np.float64)
    points = [corners.reshape(-1, 3), corners.mean(axis=1)]
    edges = np.linalg.norm(corners - np.roll(corners, 1, axis=1), axis=2).max(axis=1)
    steps = np.ceil(edges / spacing).astype(int)
    for n in np.unique(steps[steps > 1]):
        a, b, c = (corners[steps == n][:, k] for k in range(3))
        i, j = np.meshgrid(np.arange(n + 1), np.arange(n + 1))
        keep = i + j <= n
        u, v = i[keep] / n, j[keep] / n
        points.append((a[:, None] + (b - a)[:, None] * u[None, :, None]
                       + (c - a)[:, None] * v[None, :, None]).reshape(-1, 3))
    return np.concatenate(points)


def _fill_holes(mask):
    """`mask` plus every cell the border cannot reach through unset cells."""
    outside = np.zeros_like(mask)
    frontier = np.zeros_like(mask)
    frontier[[0, -1], :] = True
    frontier[:, [0, -1]] = True
    frontier &= ~mask
    while frontier.any():
        outside |= frontier
        grown = np.zeros_like(mask)
        grown[1:, :] |= frontier[:-1, :]
        grown[:-1, :] |= frontier[1:, :]
        grown[:, 1:] |= frontier[:, :-1]
        grown[:, :-1] |= frontier[:, 1:]
        frontier = grown & ~mask & ~outside
    return ~outside


class Footprint:
    """The model's plan footprint on a fine grid, and the signed distance of
    any point to its outline (positive inside).

    Built from `samples`, or, for a model too big to sample at once, from
    `bounds` (its plan corners, low then high) with `add` called per chunk of
    samples, then `close`."""

    def __init__(self, samples, cell, pad, bounds=None):
        xz = samples[:, [0, 2]] if bounds is None else np.asarray(bounds, dtype=np.float64)
        self.cell = cell
        self.lo = xz.min(axis=0) - pad
        self.shape = np.ceil((xz.max(axis=0) + pad - self.lo) / cell).astype(int) + 1
        self.occupied = np.zeros(self.shape, dtype=bool)
        self.tree = None
        if bounds is None:
            self.add(samples)
            self.close()

    def add(self, samples):
        index = ((samples[:, [0, 2]] - self.lo) / self.cell).astype(int)
        self.occupied[index[:, 0], index[:, 1]] = True

    def close(self):
        self.inside = _fill_holes(self.occupied)
        del self.occupied
        # The outline: the midpoints of the edges between inside and outside cells.
        edges = []
        for axis in (0, 1):
            a = self.inside
            b = np.roll(a, -1, axis=axis)
            change = a != b
            if axis == 0:
                change[-1, :] = False
            else:
                change[:, -1] = False
            ij = np.argwhere(change).astype(np.float64) + 0.5
            ij[:, axis] += 0.5
            edges.append(ij)
        self.outline = self.lo + np.concatenate(edges) * self.cell

    def cells(self, points):
        index = np.floor((np.asarray(points) - self.lo) / self.cell).astype(int)
        return np.clip(index, 0, np.array(self.inside.shape) - 1)

    def signed_distance(self, points):
        points = np.atleast_2d(np.asarray(points, dtype=np.float64))
        if cKDTree is not None:
            if self.tree is None:
                self.tree = cKDTree(self.outline)
            distance = self.tree.query(points)[0]
        else:
            distance = np.empty(len(points))
            for start in range(0, len(points), 2048):
                chunk = points[start:start + 2048]
                d2 = ((chunk[:, None, :] - self.outline[None, :, :]) ** 2).sum(axis=2)
                distance[start:start + 2048] = np.sqrt(d2.min(axis=1))
        i, j = self.cells(points).T
        return np.where(self.inside[i, j], distance, -distance)


def _patch(fitted, original, footprint, wanted_depth, limit, tolerance, cell, samples, floor):
    """Cover the cells of `footprint` deeper than `tolerance` that a disc of
    `original` covered (None: any) and no disc in `fitted` covers, greedily from the deepest. A patch is as wide as `limit`
    allows at its centre (its depth in the footprints it must stay in) plus
    `tolerance`, at most 0.6 `cell`; it spans the surface heights under it,
    raised to `floor` (None: not raised)."""
    ij = np.argwhere(footprint.inside)
    points = footprint.lo + (ij + 0.5) * footprint.cell
    depth = wanted_depth(points)
    keep = depth >= tolerance
    points, depth = points[keep], depth[keep]
    covered = np.zeros(len(points), dtype=bool)
    if original is not None:
        for x, z, radius, _, _ in original:
            covered |= ((points - (x, z)) ** 2).sum(axis=1) <= radius ** 2
        covered = ~covered
    for x, z, radius, _, _ in fitted:
        covered |= ((points - (x, z)) ** 2).sum(axis=1) <= radius ** 2
    # Sorted along x, so a patch looks only at the samples within its reach.
    samples = samples[np.argsort(samples[:, 0], kind="stable")]
    plan = samples[:, [0, 2]]
    while not covered.all():
        k = np.flatnonzero(~covered)[np.argmax(depth[~covered])]
        x, z = points[k]
        radius = min(float(limit(points[k:k + 1])[0]) + tolerance, 0.6 * cell)
        reach = max(depth[k], radius)
        first, last = np.searchsorted(samples[:, 0], [x - reach, x + reach])
        near = ((plan[first:last] - (x, z)) ** 2).sum(axis=1)
        under = near <= reach ** 2
        if under.any():
            heights = samples[first:last][under, 1]
        else:
            heights = samples[[np.argmin(((plan - (x, z)) ** 2).sum(axis=1))], 1]
        bottom, top = heights.min(), heights.max()
        if floor is not None:
            bottom = max(bottom, floor)
        covered |= ((points - (x, z)) ** 2).sum(axis=1) <= radius ** 2
        if top > bottom or floor is None:
            fitted.append((x, z, radius, bottom, top))
    return fitted


def clip_pillars(pillars, plan, section, tolerance, ground=None, band=None):
    """The first stage of `fit_pillars`: every pillar's radius clipped to its
    centre's depth in `plan` (and, spanning the band above `ground`, in
    `section`) plus `tolerance`; a pillar left thinner than half `tolerance`
    is dropped."""
    centres = np.array([(p[0], p[1]) for p in pillars])
    depth = plan.signed_distance(centres)
    band_depth = section.signed_distance(centres) if section is not None else depth
    fitted = []
    for (x, z, radius, bottom, top), d, b in zip(pillars, depth, band_depth):
        spans = section is not None and bottom < ground + band and top > ground
        clipped = min(radius, (min(d, b) if spans else d) + tolerance)
        if clipped >= tolerance / 2:
            fitted.append((x, z, clipped, bottom, top))
    return fitted


def fit_pillars(pillars, samples, tolerance, cell, ground=None, band=None, patch=True, keep_open=False):
    """Clip `pillars` to the model sampled by `samples` and patch what the
    clipped discs leave uncovered; see the module docstring. `cell` is the
    pillar grid's column width (a patch is at most 0.6 of it).

    With `ground` and `band` (model units: where the land meets the model and
    a walking body's height above it), pillars spanning that band are also
    clipped to the model's section within it, and patches outside that
    section start at the band's top: a bulge above the band is covered for
    whatever stands taller, but a body in the band walks up to the stone
    under it rather than stopping at the bulge's outline.

    `patch=False` only clips: for a diorama whose pillar file leaves its own
    ground out, where the plan footprint is the whole slab and a patch would
    stand pillars on the walkable land. `keep_open` patches only what the
    clipping uncovered, so air the original pillars left open (a courtyard)
    stays open; fitting a fitted file again then changes nothing."""
    samples = np.asarray(samples, dtype=np.float64)
    if not pillars:
        return []
    low = min(p[3] for p in pillars)
    high = max(p[4] for p in pillars)
    samples = samples[(samples[:, 1] >= low) & (samples[:, 1] <= high)]
    grid = tolerance / 4
    pad = cell + tolerance
    plan = Footprint(samples, grid, pad)
    section = None
    if ground is not None:
        top_of_band = ground + band
        in_band = samples[(samples[:, 1] >= ground) & (samples[:, 1] <= top_of_band)]
        section = Footprint(in_band, grid, pad) if len(in_band) else None

    def spans_band(bottom, top):
        return section is not None and bottom < top_of_band and top > ground

    fitted = clip_pillars(pillars, plan, section, tolerance, ground, band)
    if not patch:
        return fitted
    before = pillars if keep_open else None

    if section is not None:
        # The band's section first, by discs that stand in the band.
        def both(points):
            return np.minimum(plan.signed_distance(points), section.signed_distance(points))

        band_discs = [p for p in fitted if spans_band(p[3], p[4])]
        band_before = [p for p in pillars if spans_band(p[3], p[4])] if keep_open else None
        others = [p for p in fitted if not spans_band(p[3], p[4])]
        band_discs = _patch(band_discs, band_before, section, section.signed_distance, both,
                            tolerance, cell, samples, None)
        fitted = others + band_discs
        # Rounded up to the pillar files' four decimals, so a written bottom
        # never dips into the band.
        floor = np.ceil(top_of_band * 1e4) / 1e4
        return _patch(fitted, before, plan, plan.signed_distance, plan.signed_distance,
                      tolerance, cell, samples, floor)
    return _patch(fitted, before, plan, plan.signed_distance, plan.signed_distance,
                  tolerance, cell, samples, None)
