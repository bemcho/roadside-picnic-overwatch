//! Compiles `assets/shaders/terrain.wesl` offline, the way Bevy's shader cache does
//! (WESL imports and conditional translation, the material's shader defs as feature
//! flags and a virtual `constants` module), then validates the result with naga.
//!
//! A WESL error otherwise shows only when the game runs. Imports are resolved from
//! the Bevy sources in the cargo registry, so the test is `#[ignore]`d (run it with
//! `cargo test --release --test terrain_shader -- --ignored`).

use std::{borrow::Cow, collections::BTreeMap, fs, path::PathBuf};

use wesl::{
    CompileOptions, Resolver,
    error::ResolveError,
    syntax::{ModulePath, PathOrigin},
};

/// Shader defs Bevy sets for the terrain's mesh pipeline and extended standard material.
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
        if path.origin == PathOrigin::Absolute {
            let name = path.components.join("/");
            let file = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("assets")
                .join(format!("{name}.wesl"));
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

fn check(variant: &str, flags: &[&str]) {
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
        components: vec!["shaders".into(), "terrain".into()],
    };
    let compiled = wesl::compile(&root, &options, &registry)
        .unwrap_or_else(|e| panic!("{variant}: WESL: {}", e.diagnostic().render_plain()));
    let source = compiled.to_string();
    let module = naga::front::wgsl::parse_str(&source)
        .unwrap_or_else(|e| panic!("{variant}: WGSL: {}", e.emit_to_string(&source)));
    naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::all(),
    )
    .validate(&module)
    .unwrap_or_else(|e| panic!("{variant}: naga: {}", e.emit_to_string(&source)));
}

#[test]
#[ignore = "resolves Bevy's shaders from the cargo registry"]
fn terrain_shader_compiles_forward() {
    check("forward", &[]);
}

#[test]
#[ignore = "resolves Bevy's shaders from the cargo registry"]
fn terrain_shader_compiles_forward_with_distance_fog() {
    check("forward+fog", &["DISTANCE_FOG"]);
}

#[test]
#[ignore = "resolves Bevy's shaders from the cargo registry"]
fn terrain_shader_compiles_deferred_prepass() {
    check(
        "prepass",
        &[
            "PREPASS_PIPELINE",
            "PREPASS_FRAGMENT",
            "DEFERRED_PREPASS",
            "NORMAL_PREPASS_OR_DEFERRED_PREPASS",
        ],
    );
}
