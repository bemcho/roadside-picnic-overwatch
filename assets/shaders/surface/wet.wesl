// What water does to a surface.

struct Wetted {
    albedo: vec3<f32>,
    roughness: f32,
    normal: vec3<f32>,
}

// A surface of `porosity` (0 steel to 1 soil) as wet as `wet`, under `puddle`
// of standing water. Not built yet: the surface comes back dry.
fn wet_surface(
    albedo: vec3<f32>, roughness: f32, normal: vec3<f32>, porosity: f32, wet: f32, puddle: f32,
) -> Wetted {
    return Wetted(albedo, roughness, normal);
}

// The slope along x and z of the rings raindrops leave on standing water.
// Not built yet: the water lies still.
fn ripples(p: vec2<f32>, time: f32, w: f32) -> vec2<f32> {
    return vec2<f32>(0.0);
}
