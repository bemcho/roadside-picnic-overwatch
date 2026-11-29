# Tooling issues (work queue)

Defects in this repo's tooling (`tools/`, the asset pipeline, build and playtest
setup, agent docs) found while using it. Game features and bugs go in
`doc/to-do.txt`, not here. Agents read this before using or changing that
tooling, fix entries when cheap or when the task touches them (deleting the
entry in the same commit as the fix), and report new and open entries to the
human. Each entry: what is wrong, how it shows, where, when it was found, and a
suggested fix.

## Compiled Python caches are tracked

- **What:** `tools/__pycache__/compress_glb_textures.cpython-310.pyc` and
  `sample_landmark_ground.cpython-310.pyc` were committed with the first import
  (7cfb8d9), although `.gitignore` lists `__pycache__/`.
- **How it shows:** any run that imports these tools (pipeline scripts, the
  playtest helpers) rewrites the `.pyc` files and dirties the tree. Every
  playtest has to end with `git checkout -- tools/__pycache__/`.
- **Found:** 2026-11-29, during the hangar-stutter playtests (it has been the
  case for every playtest).
- **Fix:** `git rm --cached -r tools/__pycache__` on a branch, then drop the
  checkout step from the playtest notes.

## No built-in frame-time log for hitch hunts

- **What:** measuring a hitch needs either a `bevy/trace_chrome` build
  (multi-GB traces) or a temporary system that logs each frame's
  `Time<Real>` delta and the stalker's position, which must be added and
  removed again (done for the hangar stutter, 2026-11-29).
  `RenderDiagnosticsPlugin` stretches stalls to over 1 s, so it can't time hitches.
- **How it shows:** every stutter investigation edits game code just to log,
  and risks committing the temporary system.
- **Fix:** a small system behind an env var (e.g. `RP_LOG_FRAMES=1`) that logs
  frames over a threshold with the stalker's position, documented under
  **RAM and GPU** in `doc/world-reference.md`. Pairs with the frame-hitch
  correlator queued in agentic-tooling's `todo-issues.md`.
