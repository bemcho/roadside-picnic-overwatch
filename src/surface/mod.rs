//! Procedural surfaces: ground, concrete and metal drawn from maps and layers
//! our own code makes. Plain Rust with no Roadside content, in the shape of the
//! template crate it is to become (`gt_surface`).

// The bake runs only as an ignored test (`bake_surface_maps`), as the world
// dumps do; the game loads the encoded maps.
#[cfg(test)]
mod bake;
#[cfg(test)]
mod trace;
pub(crate) mod water;

/// The numbers of `const NAME: type = value;` in a shader's source: one for a
/// scalar, a vector's components for `vecN<f32>(a, b, c)`. For the tests that
/// pin a shader's constants to the Rust that bakes or places the same thing.
#[cfg(test)]
pub(crate) fn shader_numbers(source: &str, name: &str) -> Vec<f32> {
    let declaration = format!("const {name}: ");
    let value = source
        .split_once(&declaration)
        .and_then(|(_, rest)| rest.split_once(" = "))
        .and_then(|(_, rest)| rest.split_once(';'))
        .unwrap_or_else(|| panic!("shader constant {name} is missing"))
        .0;
    let list = value.split_once('(').map_or(value, |(_, inner)| inner);
    list.trim_end_matches(')')
        .split(',')
        .map(|number| {
            number
                .trim()
                .parse()
                .unwrap_or_else(|_| panic!("shader constant {name} is not numbers: {value}"))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOURCE: &str = "const A: f32 = 3.0;\nconst B: vec3<f32> = vec3<f32>(0.0, 0.75, -1.5);\n";

    #[test]
    fn a_constant_is_read_as_its_numbers() {
        assert_eq!(shader_numbers(SOURCE, "A"), [3.0]);
        assert_eq!(shader_numbers(SOURCE, "B"), [0.0, 0.75, -1.5]);
    }
}
