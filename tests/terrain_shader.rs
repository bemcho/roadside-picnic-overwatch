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

/// Everything the gt_surface swap rewrites: where the surface library comes from and its mangled module prefix.
mod adapter {
    use wesl::syntax::{ModulePath, PathOrigin};

    /// The library is gt_surface's: its package, served from the crate's sources.
    pub(super) fn library_source(path: &ModulePath) -> Option<&'static str> {
        if path.origin != PathOrigin::Package("gt_surface".into()) {
            return None;
        }
        let import = format!("gt_surface::{}", path.components.join("::"));
        gt_surface::SHADER_LIBRARY
            .iter()
            .find(|module| module.import == import)
            .map(|module| module.source)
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
    for def in DEFS.iter().chain(flags) {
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
