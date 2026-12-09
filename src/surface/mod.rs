//! Procedural surfaces: ground, concrete and metal drawn from maps our own
//! generators bake. Plain Rust with no Roadside content, in the shape of the
//! template crate it is to become (`gt_surface`).

// The bake runs only as an ignored test (`bake_surface_maps`), as the world
// dumps do; the game loads the encoded maps.
#[cfg(test)]
mod bake;
