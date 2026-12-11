//! Compiles `assets/shaders/{terrain,cutaway}.wesl` offline, the way Bevy's shader cache
//! does (WESL imports, among them the surface library, which is `gt_surface`'s and served from
//! its sources, and conditional translation, the material's shader defs as feature flags and a
//! virtual `constants` module), then validates the result with naga. The crate compiles its
//! library itself.
//!
//! A WESL error otherwise shows only when the game runs. Imports are resolved from
//! the Bevy sources in the cargo registry, so the test is `#[ignore]`d (run it with
//! `cargo test --release --test terrain_shader -- --ignored`).
//!
//! The same composition feeds a golden trace of the eleven material variants
//! (`tests/fixtures/surface_shader_trace.csv`), recorded on today's code before
//! the `gt_surface` swap and compared line for line after it. The controller
//! records it:
//!
//! ```text
//! pwq test --single "golden baseline before the gt_surface swap" --nocapture --test terrain_shader --ignored record_shader_trace
//! grep -h '^TRACE shader ' <job log> | cut -d' ' -f3- > tests/fixtures/surface_shader_trace.csv
//! ```
//!
//! and compares it with `pwq test --test terrain_shader --ignored shader_trace_matches_the_fixture`.
//! Only the [`adapter`] module is ported.
//!
//! The weathered paints' shaders (`assets/shaders/weathering/`, over `StandardMaterial`) are
//! compiled the same way and have a golden trace of their own,
//! `tests/fixtures/weathering_shader_trace.csv`; the stock one is never edited. The controller
//! records it:
//!
//! ```text
//! pwq test --single "record: weathering shaders" --nocapture --test terrain_shader --ignored record_weathering_shader_trace
//! grep -h '^TRACE weathering ' <job log> | cut -d' ' -f3- > tests/fixtures/weathering_shader_trace.csv
//! ```
//!
//! The ground fog's and the plants' wind shaders (`assets/shaders/{ground_fog,plant_wind}.wesl`)
//! are compiled the same way, seven variants, and have a golden trace of their own,
//! `tests/fixtures/fog_shader_trace.csv`, recorded on today's single files before the `gt_atmos`
//! fog swap: a row per variant, then a `decl` row per composed declaration, so a mismatch names
//! the first declaration that differs. The controller records it:
//!
//! ```text
//! pwq test --single "golden baseline before the gt_atmos fog swap" --nocapture --test terrain_shader --ignored record_fog_shader_trace
//! grep -h '^TRACE fogshader ' <job log> | cut -d' ' -f3- > tests/fixtures/fog_shader_trace.csv
//! ```
//!
//! and compares it with `pwq test --test terrain_shader --ignored fog_shader_trace_matches_the_fixture`.
//! Only the [`adapter`] module is ported.

use std::{borrow::Cow, collections::BTreeMap, fs, path::PathBuf};

use wesl::{
    CompileOptions, Mangler, Resolver,
    error::ResolveError,
    syntax::{ModulePath, PathOrigin},
};

/// Shader defs Bevy sets for the mesh pipeline and extended standard material of the
/// terrain and of the hangar shell.
const DEFS: &[&str] = &[
    "VERTEX_POSITIONS",
    "VERTEX_NORMALS",
    "VERTEX_UVS",
    "VERTEX_UVS_A",
    "VERTEX_TANGENTS",
    "VERTEX_COLORS",
    "VERTEX_OUTPUT_INSTANCE_INDEX",
    "TONEMAP_IN_SHADER",
    "STANDARD_MATERIAL_NORMAL_MAP",
    "ENVIRONMENT_MAP",
    "SHADOW_FILTER_METHOD_GAUSSIAN",
];
const INTS: &[(&str, u32)] = &[
    ("MATERIAL_BIND_GROUP", 3),
    ("MAX_DIRECTIONAL_LIGHTS", 10),
    ("MAX_CASCADES_PER_LIGHT", 4),
    ("TONEMAPPING_LUT_TEXTURE_BINDING_INDEX", 18),
    ("TONEMAPPING_LUT_SAMPLER_BINDING_INDEX", 19),
    ("VIEW_BIND_GROUP", 0),
    ("MAX_RECT_LIGHTS", 4),
    ("PER_OBJECT_BUFFER_BATCH_SIZE", 64),
];

const PREPASS: &[&str] = &[
    "PREPASS_PIPELINE",
    "PREPASS_FRAGMENT",
    "DEFERRED_PREPASS",
    "NORMAL_PREPASS_OR_DEFERRED_PREPASS",
];
const NONE: &[&str] = &[];
const FOG: &[&str] = &["DISTANCE_FOG"];
/// What `SurfaceKey` sets for `SurfaceDetail::Procedural` and `Unfiltered`.
const PROCEDURAL: &[&str] = &["SURFACE_PROCEDURAL"];
const UNFILTERED: &[&str] = &["SURFACE_PROCEDURAL", "SURFACE_UNFILTERED"];
/// What Bevy sets for a mesh with a second UV lane: the cordon's panels (`WallModel::batch`).
const UVS_B: &[&str] = &["VERTEX_UVS_B"];
/// What Bevy sets for a mesh in a visibility range's fade (the wall's chunks fade out by distance).
const DITHER: &[&str] = &["VISIBILITY_RANGE_DITHER"];
/// What the fog pass's pipeline sets (`render.rs`, `specialize`): the view's shadow filter, which
/// replaces `DEFS`' Gaussian one (`compile`), and the two keys of the view layout.
const FOG_VIEW: &[&str] = &["SHADOW_FILTER_METHOD_HARDWARE_2X2"];
const MULTISAMPLED: &[&str] = &["MULTISAMPLED"];
const ATMOSPHERE: &[&str] = &["ATMOSPHERE"];
/// What Bevy sets for the plant material's prepass, and for the motion vectors (the previous
/// frame's bend).
const PLANT_PREPASS: &[&str] = &["PREPASS_PIPELINE", "NORMAL_PREPASS_OR_DEFERRED_PREPASS"];
const MOTION: &[&str] = &["MOTION_VECTOR_PREPASS"];

/// Everything the gt_surface swap rewrites: where the surface library comes from and its mangled module prefix.
mod adapter {
    use wesl::syntax::{ModulePath, PathOrigin};

    /// The libraries are the crates': `gt_surface`'s and `gt_atmos`'s packages, served from the
    /// crates' sources.
    pub(super) fn library_source(path: &ModulePath) -> Option<&'static str> {
        let PathOrigin::Package(package) = &path.origin else {
            return None;
        };
        let import = format!("{package}::{}", path.components.join("::"));
        match package.as_str() {
            "gt_surface" => gt_surface::SHADER_LIBRARY
                .iter()
                .find(|module| module.import == import)
                .map(|module| module.source),
            "gt_atmos" => gt_atmos::SHADER_MODULES
                .iter()
                .find(|module| module.import == import)
                .map(|module| module.source),
            _ => None,
        }
    }

    /// The module path of the library's module `name`.
    pub(super) fn library_module(name: &str) -> ModulePath {
        ModulePath {
            origin: PathOrigin::Package("gt_surface".into()),
            components: vec!["plugin".into(), name.into()],
        }
    }

    /// The library's modules' mangled prefix under wesl's default (escape) mangler.
    pub(super) const LIBRARY_PREFIX: &str = "_1gt_surface_plugin_";

    /// The fog library's modules' mangled prefix (`gt_atmos`'s: wesl's escape mangler writes a
    /// declaration of module `layer` as `_1gt_atmos_plugin_fog_layer_<name>`, with `_<n>` in
    /// front of a name that holds `n` underscores) and its modules, written into the trace as
    /// nothing: a moved declaration reads as it did in the single file.
    pub(super) const FOG_PREFIX: &str = "_1gt_atmos_plugin_fog_";
    pub(super) const FOG_MODULES: &[&str] = &[
        "types", "noise", "sample", "light", "layer", "clouds", "bend",
    ];

    /// The reviewed renames of the swap, (today's name, the library's name), each a whole
    /// identifier: the library's neutral names, the overlay's, and the uniform's lanes as the
    /// fragment reads them (`ground.` and the lane): the game's four lanes are `extra`'s.
    pub(super) const RENAMES: &[(&str, &str)] = &[
        ("harmont", "settled"),
        ("vapor", "sources"),
        ("vapor_look", "source_look"),
        ("vapor_over_patches", "dense_over_sources"),
        ("vapor_on", "sources_on"),
        ("outside_hall", "outside_clear_box"),
        ("shroud_mask", "overlay"),
        ("shroud_sampler", "overlay_sampler"),
        ("ground.shroud", "ground.extra[0]"),
        ("ground.mist", "ground.extra[1]"),
        ("ground.mist_shown", "ground.extra[2]"),
        ("ground.mist_clear", "ground.extra[3]"),
    ];

    /// `text` of the composed shader with the library's mangled prefix off.
    pub(super) fn without_library(text: &str) -> String {
        FOG_MODULES.iter().fold(text.to_string(), |text, module| {
            strip_prefix(&text, &format!("{FOG_PREFIX}{module}_"))
        })
    }

    /// Writes a declaration of the composed shader as the trace records it: the library's
    /// prefix off, then each renamed identifier back to today's name.
    pub(super) fn normalise(text: &str) -> String {
        RENAMES
            .iter()
            .fold(without_library(text), |text, (old, new)| {
                super::replace_identifier(&text, new, old)
            })
    }

    /// `text` without `prefix` wherever it stands, and the `_<n>` the mangler puts after it.
    fn strip_prefix(text: &str, prefix: &str) -> String {
        let mut out = String::with_capacity(text.len());
        let mut rest = text;
        while let Some(at) = rest.find(prefix) {
            out.push_str(&rest[..at]);
            rest = &rest[at + prefix.len()..];
            if let Some(escaped) = rest.strip_prefix('_') {
                let digits = escaped.chars().take_while(char::is_ascii_digit).count();
                if digits > 0 {
                    rest = &escaped[digits..];
                }
            }
        }
        out.push_str(rest);
        out
    }

    /// Whether the trace leaves the declaration (as `normalise` wrote it) out: the uniform's
    /// struct, whose field order the swap changes. `the_uniform_matches_the_rust_struct` in the
    /// template proves it; today it is left out too, so the baseline is recorded without it.
    pub(super) fn dropped(text: &str) -> bool {
        text.starts_with("struct GroundFog")
    }
}

/// A shader that exists only here: it calls every function of the weathering library, which a
/// compile of a family's shader does not (WESL leaves out what nothing calls), with the library's
/// own parameters, so each one is checked by naga.
const COMMON_CHECK: (&str, &str) = (
    "shaders/weathering/common_check",
    r"
import package::shaders::weathering::common::{
    biplanar_fbm, biplanar_grad, biplanar_tilt_grad, biplanar_tilt_toksvig_grad, facing_wet, foot_grime,
    across_the_face, footprint, instance_floor, instance_seed, modulate, rain_streaks, vertical_fbm, whiteout,
};
@group(constants::MATERIAL_BIND_GROUP) @binding(200) var tex: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(201) var samp: sampler;
@fragment
fn fragment(
    @location(0) world: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) @interpolate(flat) instance: u32,
) -> @location(0) vec4<f32> {
    let fp = footprint(world);
    let color = biplanar_grad(tex, samp, world, normal, 4.0, fp);
    let tilt = biplanar_tilt_grad(tex, samp, world, normal, 4.0, fp);
    let toksvig = biplanar_tilt_toksvig_grad(tex, samp, world, normal, 4.0, fp);
    let lit = whiteout(normal, tilt + toksvig.xyz, 0.5);
    let tone = modulate(color.rgb, color.rgb, 0.2, 0.3, 1.0);
    let wetted = facing_wet(tone, 0.9, lit, 1.0, 0.5);
    let seed = instance_seed(instance);
    let patches = biplanar_fbm(world, lit, 29.0, 0.8, 2, fp.width);
    let columns = vertical_fbm(world, lit, 3.0, world.y, 0.35, 2, fp.width) + across_the_face(world, lit);
    let grime = patches + columns + foot_grime(world.y - instance_floor(instance, -0.25), 0.5) + rain_streaks(world, lit, fp.width);
    return vec4<f32>(wetted.albedo * grime, seed.x + seed.y + wetted.roughness + toksvig.w);
}
",
);

/// A shader that exists only here, for the wrecks' states (`wreck.wesl`): the way `hull.wesl` calls
/// them, with the surface's fields by value and the sets as the hull binds them. A compile of
/// `wreck` alone would leave out every function nothing calls.
const WRECK_CHECK: (&str, &str) = (
    "shaders/weathering/wreck_check",
    r"
import package::shaders::weathering::common::footprint;
import package::shaders::weathering::wreck::{
    WreckSurface, burn_of_shade, burn_slope_of_shade_edge, wreck_layers,
};
@group(constants::MATERIAL_BIND_GROUP) @binding(200) var paint_surface: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(201) var rust_surface: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(202) var samp: sampler;
@fragment
fn fragment(
    @location(0) world: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) shade: f32,
    @location(3) wreck: vec4<f32>,
) -> @location(0) vec4<f32> {
    let fp = footprint(world);
    let burn = burn_of_shade(shade);
    let slope = burn_slope_of_shade_edge(fwidth(shade));
    let hull = WreckSurface(vec3<f32>(0.5), 0.9, 0.0);
    let lit = wreck_layers(hull, burn, slope, wreck, world, normal, fp, paint_surface, rust_surface, samp);
    return vec4<f32>(lit.color, lit.roughness + lit.metallic);
}
",
);

struct Registry {
    constants: String,
}

impl Registry {
    /// `bevy_pbr::render::pbr_fragment` lives at `bevy_pbr-<ver>/src/render/pbr_fragment.wesl`.
    fn find(&self, path: &ModulePath) -> Option<PathBuf> {
        let PathOrigin::Package(name) = &path.origin else {
            return None;
        };
        let home = std::env::var("CARGO_HOME")
            .map(PathBuf::from)
            .or_else(|_| std::env::var("HOME").map(|h| PathBuf::from(h).join(".cargo")))
            .ok()?;
        let src = fs::read_dir(home.join("registry/src")).ok()?;
        for index in src.flatten() {
            let Ok(crates) = fs::read_dir(index.path()) else {
                continue;
            };
            for krate in crates.flatten() {
                let dir = krate.file_name().to_string_lossy().into_owned();
                if !dir.starts_with(&format!("{name}-0.20")) {
                    continue;
                }
                let mut file = krate.path().join("src");
                file.extend(&path.components);
                file.set_extension("wesl");
                if file.exists() {
                    return Some(file);
                }
            }
        }
        None
    }
}

impl Resolver for Registry {
    /// Bevy's own rule: a package named `bevy_pbr/bevy_core_pipeline` is `bevy_core_pipeline`.
    fn canonical_path(&self, path: &ModulePath) -> ModulePath {
        match &path.origin {
            PathOrigin::Package(pkg) if pkg.contains('/') => ModulePath {
                origin: PathOrigin::Package(pkg.rsplit('/').next().unwrap_or(pkg).into()),
                components: path.components.clone(),
            },
            _ => path.clone(),
        }
    }

    fn resolve_source(&self, path: &ModulePath) -> Result<Cow<'_, str>, ResolveError> {
        let path = &self.canonical_path(path);
        if path.origin == PathOrigin::Package("constants".into()) && path.components.is_empty() {
            return Ok(Cow::Borrowed(&self.constants));
        }
        if let Some(source) = adapter::library_source(path) {
            return Ok(Cow::Borrowed(source));
        }
        if path.origin == PathOrigin::Absolute {
            let name = path.components.join("/");
            for (check, source) in [COMMON_CHECK, WRECK_CHECK] {
                if name == check {
                    return Ok(Cow::Borrowed(source));
                }
            }
            let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
            let file = root.join("assets").join(format!("{name}.wesl"));
            return fs::read_to_string(file)
                .map(Cow::Owned)
                .map_err(|e| ResolveError::ModuleNotFound(path.clone(), e.to_string()));
        }
        let missing = |why: &str| ResolveError::ModuleNotFound(path.clone(), why.into());
        let file = self
            .find(path)
            .ok_or_else(|| missing("not in the cargo registry"))?;
        fs::read_to_string(file)
            .map(Cow::Owned)
            .map_err(|e| missing(&e.to_string()))
    }
}

/// Composes the shader at `assets/<shader>.wesl`
/// with `flags` set, as Bevy's shader cache does, panicking on a WESL error.
fn compile(shader: &str, variant: &str, flags: &[&str]) -> wesl::CompileResult {
    let variant = &format!("{shader} {variant}");
    let mut options = CompileOptions {
        imports: true,
        condcomp: true,
        visibility: false,
        ..Default::default()
    };
    let mut constants = BTreeMap::new();
    // The shadow filters are exclusive: a set naming the view's hardware one replaces the
    // Gaussian one of `DEFS` (Bevy's `@elif` chain would take the Gaussian first).
    let hardware = flags.contains(&"SHADOW_FILTER_METHOD_HARDWARE_2X2");
    let defs = DEFS
        .iter()
        .filter(|def| !(hardware && **def == "SHADOW_FILTER_METHOD_GAUSSIAN"));
    for def in defs.chain(flags) {
        options.features.flags.insert((*def).into(), true.into());
    }
    for (name, value) in INTS {
        options.features.flags.insert((*name).into(), true.into());
        constants.insert(*name, value.to_string());
    }
    let registry = Registry {
        constants: constants
            .iter()
            .map(|(n, v)| format!("const {n} = {v};\n"))
            .collect(),
    };
    let root = ModulePath {
        origin: PathOrigin::Absolute,
        components: shader.split('/').map(Into::into).collect(),
    };
    wesl::compile(&root, &options, &registry)
        .unwrap_or_else(|e| panic!("{variant}: WESL: {}", e.diagnostic().render_plain()))
}

/// Compiles the shader at `assets/<shader>.wesl` with `flags` set, then parses and
/// validates the result with naga.
fn check(shader: &str, variant: &str, flags: &[&str]) {
    let source = compile(shader, variant, flags).to_string();
    let variant = &format!("{shader} {variant}");
    let module = naga::front::wgsl::parse_str(&source)
        .unwrap_or_else(|e| panic!("{variant}: WGSL: {}", e.emit_to_string(&source)));
    naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::all(),
    )
    .validate(&module)
    .unwrap_or_else(|e| panic!("{variant}: naga: {}", e.emit_to_string(&source)));
}

/// The flags of every set in `sets`.
fn together<'a>(sets: &[&[&'a str]]) -> Vec<&'a str> {
    sets.concat()
}

/// A test per variant, so a failure names it.
macro_rules! variants {
    ($($name:ident: $shader:literal, $variant:literal, [$($flag:expr),*];)*) => {$(
        #[test]
        #[ignore = "resolves Bevy's shaders from the cargo registry"]
        fn $name() {
            check($shader, $variant, &together(&[$($flag),*]));
        }
    )*};
}

variants! {
    terrain_shader_compiles_forward: "shaders/terrain", "forward", [NONE];
    terrain_shader_compiles_forward_with_distance_fog: "shaders/terrain", "forward+fog", [FOG];
    terrain_shader_compiles_deferred_prepass: "shaders/terrain", "prepass", [PREPASS];
    terrain_shader_compiles_procedural: "shaders/terrain", "procedural", [FOG, PROCEDURAL];
    terrain_shader_compiles_procedural_prepass: "shaders/terrain", "procedural prepass", [PREPASS, PROCEDURAL];
    terrain_shader_compiles_unfiltered: "shaders/terrain", "unfiltered", [FOG, UNFILTERED];
    cutaway_shader_compiles_forward: "shaders/cutaway", "forward", [NONE];
    cutaway_shader_compiles_deferred_prepass: "shaders/cutaway", "prepass", [PREPASS];
    cutaway_shader_compiles_procedural: "shaders/cutaway", "procedural", [PROCEDURAL];
    cutaway_shader_compiles_procedural_prepass: "shaders/cutaway", "procedural prepass", [PREPASS, PROCEDURAL];
    cutaway_shader_compiles_unfiltered: "shaders/cutaway", "unfiltered", [UNFILTERED];
    weathering_cordon_compiles_procedural: "shaders/weathering/cordon", "procedural", [PROCEDURAL, UVS_B, DITHER];
    weathering_cordon_compiles_procedural_prepass: "shaders/weathering/cordon", "procedural prepass", [PREPASS, PROCEDURAL, UVS_B, DITHER];
    weathering_cordon_compiles_unfiltered: "shaders/weathering/cordon", "unfiltered", [UNFILTERED, UVS_B, DITHER];
    weathering_masonry_compiles_procedural: "shaders/weathering/masonry", "procedural", [PROCEDURAL, DITHER];
    weathering_masonry_compiles_procedural_prepass: "shaders/weathering/masonry", "procedural prepass", [PREPASS, PROCEDURAL, DITHER];
    weathering_masonry_compiles_unfiltered: "shaders/weathering/masonry", "unfiltered", [UNFILTERED, DITHER];
    weathering_masonry_compiles_without_the_dither: "shaders/weathering/masonry", "procedural no dither", [PROCEDURAL];
    weathering_hull_compiles_procedural: "shaders/weathering/hull", "procedural", [PROCEDURAL, DITHER];
    weathering_hull_compiles_procedural_prepass: "shaders/weathering/hull", "procedural prepass", [PREPASS, PROCEDURAL, DITHER];
    weathering_hull_compiles_unfiltered: "shaders/weathering/hull", "unfiltered", [UNFILTERED, DITHER];
    weathering_common_compiles_every_function: "shaders/weathering/common_check", "forward", [PROCEDURAL];
    weathering_common_compiles_every_function_unfiltered: "shaders/weathering/common_check", "unfiltered", [UNFILTERED];
    weathering_wreck_compiles_procedural: "shaders/weathering/wreck_check", "procedural", [PROCEDURAL];
    weathering_wreck_compiles_unfiltered: "shaders/weathering/wreck_check", "unfiltered", [UNFILTERED];
    ground_fog_compiles_single_without_atmosphere: "shaders/ground_fog", "single", [FOG_VIEW];
    ground_fog_compiles_single_with_atmosphere: "shaders/ground_fog", "single+atmosphere", [FOG_VIEW, ATMOSPHERE];
    ground_fog_compiles_multisampled_without_atmosphere: "shaders/ground_fog", "multisampled", [FOG_VIEW, MULTISAMPLED];
    ground_fog_compiles_multisampled_with_atmosphere: "shaders/ground_fog", "multisampled+atmosphere", [FOG_VIEW, MULTISAMPLED, ATMOSPHERE];
    plant_wind_compiles_forward: "shaders/plant_wind", "forward", [NONE];
    plant_wind_compiles_prepass: "shaders/plant_wind", "prepass", [PLANT_PREPASS];
    plant_wind_compiles_prepass_with_motion_vectors: "shaders/plant_wind", "prepass+motion", [PLANT_PREPASS, MOTION];
}

/// The library's module prefix is the one wesl's default mangler gives, so it cannot drift.
#[test]
fn the_library_prefix_is_the_manglers() {
    let mangled = wesl::mangler::EscapeMangler.mangle(&adapter::library_module("filter"), "x");
    assert_eq!(mangled, format!("{}filter_x", adapter::LIBRARY_PREFIX));
}

/// The (shader, variant, flags) of every material variant the game draws: the terrain's six
/// and the cutaway's five, the `variants!` table's flags put together.
const MATERIALS: [(&str, &str, &[&[&str]]); 11] = [
    ("shaders/terrain", "forward", &[NONE]),
    ("shaders/terrain", "forward+fog", &[FOG]),
    ("shaders/terrain", "prepass", &[PREPASS]),
    ("shaders/terrain", "procedural", &[FOG, PROCEDURAL]),
    (
        "shaders/terrain",
        "procedural prepass",
        &[PREPASS, PROCEDURAL],
    ),
    ("shaders/terrain", "unfiltered", &[FOG, UNFILTERED]),
    ("shaders/cutaway", "forward", &[NONE]),
    ("shaders/cutaway", "prepass", &[PREPASS]),
    ("shaders/cutaway", "procedural", &[PROCEDURAL]),
    (
        "shaders/cutaway",
        "procedural prepass",
        &[PREPASS, PROCEDURAL],
    ),
    ("shaders/cutaway", "unfiltered", &[UNFILTERED]),
];

/// The weathered paints' variants, as the game draws them: a procedural detail only (a classic
/// cordon keeps its plain material), so no classic variant. Each family's rows go at the end.
const WEATHERING: [(&str, &str, &[&[&str]]); 11] = [
    (
        "shaders/weathering/cordon",
        "procedural",
        &[PROCEDURAL, UVS_B, DITHER],
    ),
    (
        "shaders/weathering/cordon",
        "procedural prepass",
        &[PREPASS, PROCEDURAL, UVS_B, DITHER],
    ),
    (
        "shaders/weathering/cordon",
        "unfiltered",
        &[UNFILTERED, UVS_B, DITHER],
    ),
    // The buildings' scans: no second UV lane; the dither is the checkpoints' (the sites' own
    // meshes have none, which is the variant without it, covered by the compile tests).
    (
        "shaders/weathering/masonry",
        "procedural",
        &[PROCEDURAL, DITHER],
    ),
    (
        "shaders/weathering/masonry",
        "procedural prepass",
        &[PREPASS, PROCEDURAL, DITHER],
    ),
    (
        "shaders/weathering/masonry",
        "unfiltered",
        &[UNFILTERED, DITHER],
    ),
    (
        "shaders/weathering/hull",
        "procedural",
        &[PROCEDURAL, DITHER],
    ),
    (
        "shaders/weathering/hull",
        "procedural prepass",
        &[PREPASS, PROCEDURAL, DITHER],
    ),
    (
        "shaders/weathering/hull",
        "unfiltered",
        &[UNFILTERED, DITHER],
    ),
    // The wrecks' states, through the check shader that calls them (`WRECK_CHECK`).
    (
        "shaders/weathering/wreck_check",
        "procedural",
        &[PROCEDURAL],
    ),
    (
        "shaders/weathering/wreck_check",
        "unfiltered",
        &[UNFILTERED],
    ),
];

/// The fixture's header line.
const TRACE_HEADER: &str = "shader,variant,declarations,fnv64";

/// The functions a WGSL text declares, as (name, text up to the next `fn`).
fn functions_of(wgsl: &str) -> Vec<(&str, &str)> {
    wgsl.split("\nfn ")
        .skip(1)
        .filter_map(|text| Some((text.split('(').next()?.trim(), text)))
        .collect()
}

/// The shell's own helpers that call a derivative pattern: they run only from `floor_paint`.
const DERIVATIVE_HELPERS: &[&str] = &["walkway", "bay"];

/// The derivative-taking functions a function's text calls: the library's patterns (`band`,
/// `stripes`, `grating`, by their mangled names) and the shell's own `DERIVATIVE_HELPERS`. They
/// take `fwidth` inside, so a call is a derivative though the caller's text holds no token.
fn derivative_calls(text: &str) -> Vec<&str> {
    const LIBRARY_PATTERNS: &[&str] = &["band", "stripes", "grating"];
    let library = text
        .split(adapter::LIBRARY_PREFIX)
        .skip(1)
        .filter_map(|rest| rest.split_once('(').map(|(callee, _)| callee))
        .filter(|callee| LIBRARY_PATTERNS.iter().any(|name| callee.ends_with(name)));
    let ours = DERIVATIVE_HELPERS.iter().copied().filter(|helper| {
        text.match_indices(helper).any(|(at, _)| {
            let before = text[..at].chars().next_back();
            before.is_none_or(|c| !(c.is_alphanumeric() || c == '_'))
                && text[at + helper.len()..].starts_with('(')
        })
    });
    library.chain(ours).collect()
}

#[test]
fn a_call_to_a_derivative_pattern_is_found_in_the_text_that_makes_it() {
    let prefix = adapter::LIBRARY_PREFIX;
    let bad = format!("wall_surface() {{ let a = {prefix}band(x, 1.0) + max(bay(p), 0.0); }}");
    assert_eq!(derivative_calls(&bad), ["band", "bay"]);
    let fine = format!(
        "wall_surface() {{ let a = {prefix}shows(x, w) + walkway_lane(p) + WEST_WALKWAY; }}"
    );
    assert!(derivative_calls(&fine).is_empty());
}

/// The hangar's procedural shader takes a screen derivative only where the fragment's flow is
/// uniform: in `fragment` and the two helpers it calls at its top (`floor_paint`, `wall_kick`,
/// which hold every `band`, `stripes` and `grating`), never in a layer a branch may skip. naga
/// does not check this in a fragment (`DISABLE_UNIFORMITY_REQ_FOR_FRAGMENT_STAGE`), so a
/// derivative added to `wall_surface` would compile and draw garbage at its edges. Only the
/// shell's own functions and the surface library's are looked at, not Bevy's.
#[test]
#[ignore = "resolves Bevy's shaders from the cargo registry"]
fn the_hangars_procedural_shader_takes_derivatives_only_at_the_top_of_the_fragment() {
    const DERIVATIVES: &[&str] = &[
        "dpdx",
        "dpdy",
        "fwidth",
        "textureSample(",
        "textureSampleBias(",
    ];
    const OURS_AT_THE_TOP: &[&str] = &["fragment", "floor_paint", "wall_kick"];
    const LIBRARY_PATTERNS: &[&str] = &["band", "stripes", "grating"];
    let own = fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/assets/shaders/cutaway.wesl"
    ))
    .expect("the hangar shader");
    let own: Vec<&str> = own
        .lines()
        .filter_map(|line| line.strip_prefix("fn "))
        .filter_map(|rest| rest.split('(').next())
        .collect();
    assert!(own.contains(&"wall_surface") && own.contains(&"floor_paint"));
    for (variant, flags) in [
        ("procedural", PROCEDURAL),
        ("procedural prepass", &[PREPASS, PROCEDURAL].concat()[..]),
    ] {
        let wgsl = compile("shaders/cutaway", variant, &together(&[flags])).to_string();
        let mut looked_at = 0;
        for (name, text) in functions_of(&wgsl) {
            let allowed = if let Some(item) = name.strip_prefix(adapter::LIBRARY_PREFIX) {
                LIBRARY_PATTERNS
                    .iter()
                    .any(|pattern| item.ends_with(pattern))
            } else if own.contains(&name) {
                OURS_AT_THE_TOP.contains(&name)
            } else {
                continue;
            };
            looked_at += 1;
            if own.contains(&name)
                && !OURS_AT_THE_TOP.contains(&name)
                && !DERIVATIVE_HELPERS.contains(&name)
            {
                assert!(
                    derivative_calls(text).is_empty(),
                    "{variant}: `{name}` calls {:?} outside the top of the fragment",
                    derivative_calls(text)
                );
            }
            if let Some(found) = DERIVATIVES.iter().find(|token| text.contains(**token)) {
                assert!(
                    allowed,
                    "{variant}: `{name}` takes `{found}` outside the top of the fragment"
                );
            }
        }
        assert!(
            looked_at > 20,
            "{variant}: only {looked_at} functions were looked at"
        );
    }
}

/// FNV-1a over `bytes`.
fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// The header, then a row per material variant: the number of its composed declarations
/// (directives included) and a hash of their text, the library's mangled prefix written as
/// `surface_` and the declarations sorted so the order of the modules does not matter.
fn shader_rows() -> Vec<String> {
    rows_of(&MATERIALS)
}

/// The header, then a row per variant of `materials`, as `shader_rows` writes them.
fn rows_of(materials: &[(&str, &str, &[&[&str]])]) -> Vec<String> {
    let mut rows = vec![TRACE_HEADER.to_string()];
    for &(shader, variant, flags) in materials {
        let syntax = compile(shader, variant, &together(flags)).syntax;
        let mut declarations: Vec<String> = syntax
            .global_directives
            .iter()
            .map(ToString::to_string)
            .chain(syntax.global_declarations.iter().map(ToString::to_string))
            .map(|text| text.replace(adapter::LIBRARY_PREFIX, "surface_"))
            .collect();
        declarations.sort();
        let name = shader.trim_start_matches("shaders/");
        rows.push(format!(
            "{name},{variant},{},{:016x}",
            declarations.len(),
            fnv1a(declarations.join("\n").as_bytes())
        ));
    }
    rows
}

/// Prints the fixture's lines for the controller to keep.
#[test]
#[ignore = "records the fixture; resolves Bevy's shaders from the cargo registry"]
fn record_shader_trace() {
    // The harness may have left its own words on the line.
    println!();
    for row in shader_rows() {
        println!("TRACE shader {row}");
    }
}

/// Today's composed shaders against the committed recording, line for line.
#[test]
#[ignore = "resolves Bevy's shaders from the cargo registry"]
fn shader_trace_matches_the_fixture() {
    let replayed = shader_rows();
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/surface_shader_trace.csv"
    );
    let text = fs::read_to_string(path).unwrap_or_else(|error| {
        panic!(
            "no shader trace at {path} ({error}). Record it with:\n\
             pwq test --single \"golden baseline before the gt_surface swap\" --nocapture \
             --test terrain_shader --ignored record_shader_trace"
        )
    });
    let recorded: Vec<&str> = text.lines().collect();
    for (line, (golden, new)) in recorded.iter().zip(&replayed).enumerate() {
        assert_eq!(new, golden, "surface_shader_trace.csv, line {}", line + 1);
    }
    assert_eq!(
        replayed.len(),
        recorded.len(),
        "the lines of surface_shader_trace.csv"
    );
}

/// Prints the weathering fixture's lines for the controller to keep.
#[test]
#[ignore = "records the fixture; resolves Bevy's shaders from the cargo registry"]
fn record_weathering_shader_trace() {
    // The harness may have left its own words on the line.
    println!();
    for row in rows_of(&WEATHERING) {
        println!("TRACE weathering {row}");
    }
}

/// The weathered paints' composed shaders against the committed recording, line for line.
#[test]
#[ignore = "resolves Bevy's shaders from the cargo registry"]
fn weathering_shader_trace_matches_the_fixture() {
    let replayed = rows_of(&WEATHERING);
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/weathering_shader_trace.csv"
    );
    let text = fs::read_to_string(path).unwrap_or_else(|error| {
        panic!(
            "no weathering shader trace at {path} ({error}). Record it with:\n\
             pwq test --single \"record: weathering shaders\" --nocapture \
             --test terrain_shader --ignored record_weathering_shader_trace"
        )
    });
    let recorded: Vec<&str> = text.lines().collect();
    for (line, (golden, new)) in recorded.iter().zip(&replayed).enumerate() {
        assert_eq!(
            new,
            golden,
            "weathering_shader_trace.csv, line {}",
            line + 1
        );
    }
    assert_eq!(
        replayed.len(),
        recorded.len(),
        "the lines of weathering_shader_trace.csv"
    );
}

/// The ground fog's and the plants' wind variants, as the game draws them: the fog pass's four
/// pipelines (single or multisampled depth, with or without the atmosphere) and the plant
/// material's forward, prepass and motion-vector prepass vertex shaders. The `variants!` table's
/// flags put together.
const FOG_SHADERS: [(&str, &str, &[&[&str]]); 7] = [
    ("shaders/ground_fog", "single", &[FOG_VIEW]),
    (
        "shaders/ground_fog",
        "single+atmosphere",
        &[FOG_VIEW, ATMOSPHERE],
    ),
    (
        "shaders/ground_fog",
        "multisampled",
        &[FOG_VIEW, MULTISAMPLED],
    ),
    (
        "shaders/ground_fog",
        "multisampled+atmosphere",
        &[FOG_VIEW, MULTISAMPLED, ATMOSPHERE],
    ),
    ("shaders/plant_wind", "forward", &[NONE]),
    ("shaders/plant_wind", "prepass", &[PLANT_PREPASS]),
    (
        "shaders/plant_wind",
        "prepass+motion",
        &[PLANT_PREPASS, MOTION],
    ),
];

/// `text` with every whole identifier `from` written `to` (an identifier is a run of letters,
/// digits and underscores, so `ground` is not found in `ground_fog`).
fn replace_identifier(text: &str, from: &str, to: &str) -> String {
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(from) {
        let (before, after) = (&rest[..at], &rest[at + from.len()..]);
        out.push_str(before);
        let whole =
            !out.chars().next_back().is_some_and(word) && !after.chars().next().is_some_and(word);
        out.push_str(if whole { to } else { from });
        rest = after;
    }
    out.push_str(rest);
    out
}

/// What is wrong with the rename `table` (today's name, the library's name) for the shader text
/// `new`: it is a bijection on whole identifiers only if no name is listed twice, no new name is
/// also an old one (the replacements would chain), no old name already stands in `new` (the
/// replacement would merge two names) and every new name stands in `new` (an entry that matches
/// nothing is stale).
fn unsound(table: &[(&str, &str)], new: &str) -> Vec<String> {
    let stands = |name: &str| replace_identifier(new, name, "\u{0}") != new;
    let mut problems = Vec::new();
    for (index, (old, now)) in table.iter().enumerate() {
        let twin = |(at, (o, n)): (usize, &(&str, &str))| at != index && (o == old || n == now);
        if table.iter().enumerate().any(twin) {
            problems.push(format!("`{old}` -> `{now}` is listed twice"));
        }
        if table.iter().any(|(o, _)| o == now) {
            problems.push(format!("`{now}` is an old name too"));
        }
        if stands(old) {
            problems.push(format!("`{old}` still stands in the new text"));
        }
        if !stands(now) {
            problems.push(format!("`{now}` matches nothing in the new text"));
        }
    }
    problems
}

/// The composed declarations of one fog or wind variant as the trace records them: (name, text),
/// the library's prefix and the renames written back, the uniform's struct left out, sorted by
/// text so the order of the modules does not matter.
fn fog_declarations(shader: &str, variant: &str, flags: &[&[&str]]) -> Vec<(String, String)> {
    use wesl::syntax::GlobalDeclaration as Item;
    let syntax = compile(shader, variant, &together(flags)).syntax;
    let directives = syntax
        .global_directives
        .iter()
        .map(|directive| ("directive".to_string(), directive.to_string()));
    let declarations = syntax.global_declarations.iter().map(|node| {
        let name = match node.node() {
            Item::Declaration(item) => item.ident.name().clone(),
            Item::TypeAlias(item) => item.ident.name().clone(),
            Item::Struct(item) => item.ident.name().clone(),
            Item::Function(item) => item.ident.name().clone(),
            Item::ConstAssert(_) => "const_assert".to_string(),
            Item::Void | Item::Compound(_) => "other".to_string(),
        };
        (name, node.to_string())
    });
    let mut kept: Vec<(String, String)> = directives
        .chain(declarations)
        .map(|(name, text)| (adapter::normalise(&name), adapter::normalise(&text)))
        .filter(|(_, text)| !adapter::dropped(text))
        .collect();
    kept.sort_by(|a, b| a.1.cmp(&b.1));
    kept
}

/// The header, a row per fog or wind variant (its declarations' number and a hash of their
/// text), then a `decl` row per declaration (its name and a hash of its text) so a mismatch
/// names the first declaration that differs.
fn fog_rows() -> Vec<String> {
    let mut rows = vec![TRACE_HEADER.to_string()];
    let mut per_declaration = Vec::new();
    for &(shader, variant, flags) in &FOG_SHADERS {
        let declarations = fog_declarations(shader, variant, flags);
        let name = shader.trim_start_matches("shaders/");
        let joined: Vec<&str> = declarations.iter().map(|(_, text)| text.as_str()).collect();
        rows.push(format!(
            "{name},{variant},{},{:016x}",
            declarations.len(),
            fnv1a(joined.join("\n").as_bytes())
        ));
        per_declaration.extend(declarations.iter().map(|(item, text)| {
            format!(
                "decl,{name} {variant},{item},{:016x}",
                fnv1a(text.as_bytes())
            )
        }));
    }
    rows.extend(per_declaration);
    rows
}

/// Prints the fog fixture's lines for the controller to keep.
#[test]
#[ignore = "records the fixture; resolves Bevy's shaders from the cargo registry"]
fn record_fog_shader_trace() {
    // The harness may have left its own words on the line.
    println!();
    for row in fog_rows() {
        println!("TRACE fogshader {row}");
    }
}

/// The fog and wind composed shaders against the committed recording, line for line: a variant
/// row first, so a changed variant shows before its `decl` rows name the declaration.
#[test]
#[ignore = "resolves Bevy's shaders from the cargo registry"]
fn fog_shader_trace_matches_the_fixture() {
    let replayed = fog_rows();
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/fog_shader_trace.csv"
    );
    let text = fs::read_to_string(path).unwrap_or_else(|error| {
        panic!(
            "no fog shader trace at {path} ({error}). Record it with:\n\
             pwq test --single \"golden baseline before the gt_atmos fog swap\" --nocapture \
             --test terrain_shader --ignored record_fog_shader_trace"
        )
    });
    let recorded: Vec<&str> = text.lines().collect();
    for (line, (golden, new)) in recorded.iter().zip(&replayed).enumerate() {
        assert_eq!(new, golden, "fog_shader_trace.csv, line {}", line + 1);
    }
    assert_eq!(
        replayed.len(),
        recorded.len(),
        "the lines of fog_shader_trace.csv"
    );
}

/// The rename table's soundness check finds what it is written to find.
#[test]
fn the_rename_check_finds_a_chained_a_merged_and_a_stale_entry() {
    let text = "fn sources_at(sources: f32) -> f32 { return sources; } var vapor_look = 1.0;";
    assert!(unsound(&[("vapor", "sources_at")], text).is_empty());
    assert_eq!(unsound(&[("vapor_look", "sources_at")], text).len(), 1);
    assert_eq!(unsound(&[("vapor", "gone")], text).len(), 1);
    let chained = [("a", "b"), ("b", "c")];
    assert!(!unsound(&chained, "b c").is_empty());
    assert_eq!(
        replace_identifier("ground ground_fog ground.x", "ground", "g"),
        "g ground_fog g.x"
    );
}

/// The renames of the table are sound for the composed shaders, and the uniform's struct, which
/// the trace leaves out, is found once in each fog variant (a filter that dropped nothing, or a
/// second struct, would leave the trace recording the wrong thing).
#[test]
#[ignore = "resolves Bevy's shaders from the cargo registry"]
fn the_struct_filter_and_the_renames_are_sound() {
    let mut text = String::new();
    for &(shader, variant, flags) in &FOG_SHADERS {
        let composed = compile(shader, variant, &together(flags));
        let structs = composed
            .syntax
            .global_declarations
            .iter()
            .map(ToString::to_string)
            .map(|text| adapter::normalise(&text))
            .filter(|text| adapter::dropped(text))
            .count();
        let expected = usize::from(shader.ends_with("ground_fog"));
        assert_eq!(structs, expected, "{shader} {variant}: dropped structs");
        text.push_str(&adapter::without_library(&composed.to_string()));
    }
    let problems = unsound(adapter::RENAMES, &text);
    assert!(problems.is_empty(), "the rename table: {problems:?}");
}
