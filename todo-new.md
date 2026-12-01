# Game work queue

Game features and bugs, by priority: work them top down. Tooling defects
(`tools/`, the asset pipeline, build and playtest setup) go in
`todo-issues.md`, not here. Agents read this before starting game work, delete
an item in the same commit that finishes it, and report the open ones relevant
to their task. Each item: what is wrong or wanted, where, and how to check it.
When you add an item that covers one of the game items carried over at the end
of `todo-issues.md`, delete that entry there in the same commit.

## High priority

## Medium priority

## Very low priority

Lane corners are tighter than the 9 m they claim: `round_corners` (src/player/vehicle/traffic.rs:236) cuts at `TURN_RADIUS * tan(turn/2)` — the right tangency distance for a 9 m circle — but then joins the two tangent points with a *quadratic Bezier*, which is a parabola, not an arc. Its curvature peaks at the apex, so the path the car actually steers is tighter than TURN_RADIUS names: measured radius is 0.718 x nominal at 90 deg (6.46 m), 0.87 at 30 deg, and 0.52 at 120 deg (4.71 m). Waypoint geometry itself is fine (the tightest centreline turn between existing waypoints is 73 m), so the problem is purely the rounding. This is the same family as the "car took a bend at 21 m/s and ran 6 m wide" note. Options: replace the quadratic with a circular arc (exact, matches the constant), or raise TURN_RADIUS by 1/0.718 so the apex equals 9 m; `Round corners` is untested at the apex, so any fix wants a test asserting the polyline's minimum circumradius at each corner. Reproduce with RouteLab (Julia, in ~/Projects/Hobby/julia-projects): `cd ~/Projects/Hobby/julia-projects && julia --startup-file=no --project=RouteLab RouteLab/bin/routelab.jl --roads ~/Projects/RustWorld/roadside-picnic-overwatch/src/world/roads.rs --out /tmp/rl`.
