# Tripo 3D work queue

Generations that wait for Tripo credits. When the credits run out (the Tripo
studio credits reset on 2026-12-20), nothing in the game waits for a model: build
it with a placeholder (a reused model, a Blender or procedural stand-in, as the
Zone catalogue's `Origin` does in `src/assets/zone.rs`) and queue the paid
generation here. Generating still needs the user's yes to the credit plan.

Each item: the asset, the placeholder the game uses meanwhile (path and where it
is spawned), the prompt, the recipe (text/image to model, rig, clips) and the
estimated credits, and what to do once it lands (pipeline steps, the code to
flip from the placeholder). Delete an item in the commit that swaps its model in.

_No open items._ Balance on 2026-12-01: 325 credits after the station wagon, pine
and feral dog (275).
