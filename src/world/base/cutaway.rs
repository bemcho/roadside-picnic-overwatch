//! Roof cutaway: the hangar's roof and upper walls disappear while the camera
//! looks inside, so the tactical view can follow the stalker indoors. Only the
//! main pass cuts; shadows still use the whole shell, keeping the hall dim.
//!
//! The same shader repaints the shell as an industrial hall: steel floor
//! plates with yellow walkway lines, the parked car's bay, a trench grate and
//! a hazard band at the door, and painted-steel walls with a hazard kick band.
//! From the procedural detail on, the floor is the baked `steel_plate` set
//! worn by live layers (`floor_surface` in the shader); the three plate
//! bindings then hold that set instead of today's 128 px swatch. The walls are
//! the `painted_steel` set with seams, chips and rust, grimed by a mask baked
//! from the shell's own colour. The flat faces past the door are the apron:
//! slabs of the baked `concrete` set, with joints, cracks, tyre stains, oil and
//! the weather's water (`deck_surface` in `cutaway.wesl`). A procedural shell
//! runs one of these layers per fragment, not all of them.

use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::pbr::{
    ExtendedMaterial, MaterialExtension, MaterialExtensionKey, MaterialExtensionPipeline,
};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, RenderPipelineDescriptor, SpecializedMeshPipelineError,
};
use bevy::shader::ShaderRef;

use crate::assets::{self, PreloadedAssets};
use crate::player::PlayerCamera;
use crate::player::vehicle::parked_vehicle;
use crate::render::{SurfaceDetail, SurfaceKey};
use crate::world::ViewFocus;

use super::Hall;

pub(in crate::world) type CutawayMaterial = ExtendedMaterial<StandardMaterial, Cutaway>;

/// Nothing is cut while the view is outside.
const UNCUT: f32 = 1.0e6;
/// Wall height left standing while cut away, above the hall floor.
const CUT_HEIGHT: f32 = 6.5;
/// Half the hall's footprint in meters, plus room to start cutting at the door.
const INTERIOR_HALF_EXTENTS: Vec2 = Vec2::new(19.0, 21.0);

#[derive(Asset, AsBindGroup, Reflect, Debug, Clone)]
#[bind_group_data(SurfaceKey)]
pub(in crate::world) struct Cutaway {
    pub(in crate::world) detail: SurfaceDetail,
    /// x: world height above which fragments are discarded.
    #[uniform(100)]
    pub(super) height: Vec4,
    /// xyz: the middle of the hall's floor in the world, where the floor paint
    /// is laid out from (the hall stands unrotated).
    #[uniform(101)]
    pub(super) floor: Vec4,
    #[texture(102)]
    #[sampler(103)]
    pub(in crate::world) plate_albedo: Handle<Image>,
    #[texture(104)]
    #[sampler(105)]
    pub(super) plate_normal: Handle<Image>,
    /// AO, roughness and metallic.
    #[texture(106)]
    #[sampler(107)]
    pub(super) plate_surface: Handle<Image>,
    /// The parked car's painted bay: x, z and yaw from the floor's middle.
    #[uniform(108)]
    pub(super) bay: Vec4,
    /// The weather's water: wet, puddles, raining (`surface_sync`).
    #[uniform(109)]
    pub(in crate::world) surface_weather: Vec4,
    /// The wall paint (the `painted_steel` set): colour, tangent normal, then AO,
    /// roughness, height and the chip field. Loaded from the procedural detail
    /// on; classic binds the default image and never reads it.
    #[texture(110)]
    #[sampler(111)]
    pub(super) paint_albedo: Handle<Image>,
    #[texture(112)]
    pub(super) paint_normal: Handle<Image>,
    #[texture(113)]
    pub(super) paint_surface: Handle<Image>,
    /// The shell's grime in its own UVs (`tools/prepare_hangar_textures.py
    /// --shell-grime`), with the same rule.
    #[texture(114)]
    #[sampler(115)]
    pub(super) shell_grime: Handle<Image>,
    /// The baked `concrete` set the apron is poured from: albedo, normal, and
    /// AO, roughness, height and the crack field. Held from the procedural
    /// detail on; a classic shell binds the fallback image and never reads them.
    #[texture(130)]
    #[sampler(131)]
    pub(in crate::world) concrete_albedo: Handle<Image>,
    #[texture(132)]
    pub(super) concrete_normal: Handle<Image>,
    #[texture(133)]
    pub(super) concrete_surface: Handle<Image>,
}

impl Cutaway {
    /// The uncut shell of a hall whose floor's middle lies at `floor`.
    pub(super) fn new(server: &AssetServer, floor: Vec3, detail: SurfaceDetail) -> Self {
        let parked = parked_vehicle(Vec3::ZERO);
        let (yaw, _, _) = parked.rotation.to_euler(EulerRot::YXZ);
        let mut cutaway = Self {
            floor: floor.extend(0.0),
            bay: Vec4::new(parked.translation.x, parked.translation.z, yaw, 0.0),
            ..default()
        };
        cutaway.set_detail(server, detail);
        cutaway
    }

    /// Draws the hall at `detail`, with the floor maps that detail reads.
    pub(in crate::world) fn set_detail(&mut self, server: &AssetServer, detail: SurfaceDetail) {
        self.detail = detail;
        let [albedo, normal, surface] = assets::hangar_floor_maps(detail);
        self.plate_albedo = assets::load_repeating(server, albedo, true);
        self.plate_normal = assets::load_repeating(server, normal, false);
        self.plate_surface = assets::load_repeating(server, surface, false);
        // The wall maps load the first time a procedural detail asks for them
        // (classic never reads them).
        if detail != SurfaceDetail::Classic && self.paint_albedo == Handle::default() {
            self.paint_albedo =
                assets::load_repeating(server, assets::SURFACE_PAINTED_STEEL_ALBEDO, true);
            self.paint_normal =
                assets::load_repeating(server, assets::SURFACE_PAINTED_STEEL_NORMAL, false);
            self.paint_surface =
                assets::load_repeating(server, assets::SURFACE_PAINTED_STEEL_SURFACE, false);
            self.shell_grime = server.load(assets::HANGAR_SHELL_GRIME);
        }
        // The concrete set the apron is poured from is held in the procedural
        // details and let go of again in classic, which never reads it.
        (
            self.concrete_albedo,
            self.concrete_normal,
            self.concrete_surface,
        ) = if detail == SurfaceDetail::Classic {
            default()
        } else {
            concrete_maps(server)
        };
    }
}

/// The `concrete` set's three maps (`tools/encode_surface_maps.py`).
pub(in crate::world) fn concrete_maps(
    server: &AssetServer,
) -> (Handle<Image>, Handle<Image>, Handle<Image>) {
    (
        assets::load_repeating(server, assets::SURFACE_CONCRETE_ALBEDO, true),
        assets::load_repeating(server, assets::SURFACE_CONCRETE_NORMAL, false),
        assets::load_repeating(server, assets::SURFACE_CONCRETE_SURFACE, false),
    )
}

impl Default for Cutaway {
    fn default() -> Self {
        Self {
            detail: SurfaceDetail::default(),
            height: Vec4::new(UNCUT, 0.0, 0.0, 0.0),
            floor: Vec4::ZERO,
            plate_albedo: Handle::default(),
            plate_normal: Handle::default(),
            plate_surface: Handle::default(),
            bay: Vec4::ZERO,
            surface_weather: Vec4::ZERO,
            paint_albedo: Handle::default(),
            paint_normal: Handle::default(),
            paint_surface: Handle::default(),
            shell_grime: Handle::default(),
            concrete_albedo: Handle::default(),
            concrete_normal: Handle::default(),
            concrete_surface: Handle::default(),
        }
    }
}

impl From<&Cutaway> for SurfaceKey {
    fn from(cutaway: &Cutaway) -> Self {
        cutaway.detail.into()
    }
}

impl MaterialExtension for Cutaway {
    fn fragment_shader() -> ShaderRef {
        assets::CUTAWAY_SHADER.into()
    }

    fn deferred_fragment_shader() -> ShaderRef {
        assets::CUTAWAY_SHADER.into()
    }

    fn specialize(
        _pipeline: &MaterialExtensionPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        key: MaterialExtensionKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        key.bind_group_data.define(descriptor);
        Ok(())
    }
}

/// Holds the concrete set from start-up in the procedural detail, so the splash
/// waits for it and the shell is never kept from drawing by a map still loading.
pub(in crate::world) fn preload_concrete(
    server: Res<AssetServer>,
    detail: Res<SurfaceDetail>,
    mut preloaded: ResMut<PreloadedAssets>,
) {
    if *detail == SurfaceDetail::Classic {
        return;
    }
    let (albedo, normal, surface) = concrete_maps(&server);
    preloaded
        .0
        .extend([albedo.untyped(), normal.untyped(), surface.untyped()]);
}

/// Lamps and cords hanging from the roof; they go with it.
#[derive(Component)]
pub(in crate::world) struct RoofFixture;

/// The material whose height is driven by the view.
#[derive(Component)]
pub(in crate::world) struct CutawayShell(pub Handle<CutawayMaterial>);

/// Past this camera distance from its focus the hall shows whole again, roof
/// and walls, as a landmark in the wider view.
const CUT_ZOOM: f32 = 120.0;

/// Cuts the shell down to its lower walls while the view focus is inside or
/// the camera looks down from above it, unless the camera is zoomed out.
pub(in crate::world) fn update_cutaway(
    focus: Query<&GlobalTransform, With<ViewFocus>>,
    cameras: Query<&GlobalTransform, With<PlayerCamera>>,
    halls: Query<(&GlobalTransform, &CutawayShell), With<Hall>>,
    mut materials: ResMut<Assets<CutawayMaterial>>,
    mut fixtures: Query<&mut Visibility, With<RoofFixture>>,
) {
    let Ok(focus) = focus.single() else {
        return;
    };
    let eye = cameras
        .single()
        .map_or(focus.translation(), GlobalTransform::translation);
    for (hall, shell) in &halls {
        let to_local = hall.affine().inverse();
        let over = |at: Vec3| {
            to_local
                .transform_point3(at)
                .xz()
                .abs()
                .cmple(INTERIOR_HALF_EXTENTS)
                .all()
        };
        let close = eye.distance(focus.translation()) < CUT_ZOOM;
        let inside = close && (over(focus.translation()) || over(eye));
        let shown = if inside {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        };
        for mut fixture in &mut fixtures {
            fixture.set_if_neq(shown);
        }
        let height = if inside {
            hall.translation().y + CUT_HEIGHT
        } else {
            UNCUT
        };
        if materials
            .get(&shell.0)
            .is_some_and(|material| material.extension.height.x != height)
            && let Some(mut material) = materials.get_mut(&shell.0)
        {
            material.extension.height.x = height;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use bevy::asset::AssetPlugin;

    use super::super::{DOOR_Z, MODEL_SCALE};
    use super::*;

    /// The paths of the three floor maps a hall built at `detail` binds.
    fn floor_maps_bound_at(detail: SurfaceDetail) -> [String; 3] {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Image>();
        let server = app.world().resource::<AssetServer>();
        let cutaway = Cutaway::new(server, Vec3::ZERO, detail);
        [
            &cutaway.plate_albedo,
            &cutaway.plate_normal,
            &cutaway.plate_surface,
        ]
        .map(|map| {
            let path = map.path().expect("a map loaded by path");
            path.path().to_string_lossy().into_owned()
        })
    }

    #[test]
    fn the_floor_binds_the_baked_plates_only_in_the_procedural_details() {
        let old = [
            assets::HANGAR_FLOOR_ALBEDO,
            assets::HANGAR_FLOOR_NORMAL,
            assets::HANGAR_FLOOR_SURFACE,
        ];
        let baked = [
            assets::SURFACE_STEEL_PLATE_ALBEDO,
            assets::SURFACE_STEEL_PLATE_NORMAL,
            assets::SURFACE_STEEL_PLATE_SURFACE,
        ];
        assert_eq!(floor_maps_bound_at(SurfaceDetail::Classic), old);
        assert_eq!(floor_maps_bound_at(SurfaceDetail::Procedural), baked);
        assert_eq!(floor_maps_bound_at(SurfaceDetail::Unfiltered), baked);
    }

    #[test]
    fn the_shader_puts_the_door_where_the_hall_has_it() {
        let shader = include_str!("../../../assets/shaders/cutaway.wesl");
        let numbers = |name| crate::surface::shader_numbers(shader, name);
        assert_eq!(numbers("DOOR_Z"), [DOOR_Z * MODEL_SCALE]);
    }

    /// The wall's paint micro-normal is metallic where the paint chips, and the lit normal takes
    /// it in full: its roughness is widened by what filtering left of the tap's length (Toksvig,
    /// spec 4) before the geometric `specular_aa`, and a rust streak's noise gates come after its
    /// column's hash. Without the change neither of these lines exists.
    #[test]
    fn the_wall_guards_its_micro_normal_and_hashes_before_it_noises() {
        let shader = include_str!("../../../assets/shaders/cutaway.wesl");
        assert!(shader.contains(
            "specular_aa(roughen(roughness, (1.0 - micro_length) / micro_length), n_dx, n_dy)"
        ));
        assert!(shader.contains("paint_normal, paint_sampler, uv, uv_dx, uv_dy).xyz * 2.0 - 1.0"));
        let (_, streaks) = shader
            .split_once("fn rust_streaks(")
            .expect("the rust streaks");
        let hashed = streaks
            .find("if carries > 0.0 {")
            .expect("a gate on the hash");
        let noised = streaks.find("dampness(").expect("the noise gate");
        assert!(hashed < noised, "the hash is looked at before the noise");
    }

    /// The wall's rust streaks fade out between 3 and 4 mm pixels: a bare `if w < 0.004` switched
    /// them off at full strength, a hard line across a receding wall that popped with the zoom.
    #[test]
    fn the_wall_fades_its_rust_streaks_out_and_does_not_cut_them() {
        let shader = include_str!("../../../assets/shaders/cutaway.wesl");
        let numbers = |name| crate::surface::shader_numbers(shader, name);
        let [from] = numbers("STREAK_FADE_FROM")[..] else {
            panic!("one start");
        };
        let [to] = numbers("STREAK_FADE_TO")[..] else {
            panic!("one end");
        };
        assert!(
            0.0 < from && from < to,
            "a fade has a width: {from} to {to}"
        );
        assert!(shader.contains("1.0 - smoothstep(STREAK_FADE_FROM, STREAK_FADE_TO, w)"));
        assert!(shader.contains("streaks = streak_show * rust_streaks(q, w)"));
        assert!(
            !shader.contains("if w <"),
            "no bare cut on the pixel's footprint"
        );
    }

    #[test]
    fn the_roof_is_cut_only_while_the_view_is_inside_the_hall() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<CutawayMaterial>()
            .add_systems(Update, update_cutaway);
        let shell = app
            .world_mut()
            .resource_mut::<Assets<CutawayMaterial>>()
            .add(CutawayMaterial::default());
        app.world_mut().spawn((
            Hall,
            GlobalTransform::from_xyz(40.0, 12.0, -128.0),
            CutawayShell(shell.clone()),
        ));
        let focus = app
            .world_mut()
            .spawn((ViewFocus, GlobalTransform::from_xyz(42.0, 13.0, -120.0)))
            .id();
        let lamp = app
            .world_mut()
            .spawn((RoofFixture, Visibility::Inherited))
            .id();
        let lamp_visibility = |app: &App| *app.world().get::<Visibility>(lamp).expect("lamp");
        let height = |app: &App| {
            app.world()
                .resource::<Assets<CutawayMaterial>>()
                .get(&shell)
                .expect("shell material")
                .extension
                .height
                .x
        };
        app.update();
        assert_eq!(height(&app), 12.0 + CUT_HEIGHT);
        assert_eq!(lamp_visibility(&app), Visibility::Hidden);

        *app.world_mut()
            .get_mut::<GlobalTransform>(focus)
            .expect("focus") = GlobalTransform::from_xyz(40.0, 13.0, -60.0);
        app.update();
        assert_eq!(height(&app), UNCUT);
        assert_eq!(lamp_visibility(&app), Visibility::Inherited);
    }

    fn wall_maps(shell: &Cutaway) -> [&Handle<Image>; 4] {
        [
            &shell.paint_albedo,
            &shell.paint_normal,
            &shell.paint_surface,
            &shell.shell_grime,
        ]
    }

    #[test]
    fn the_wall_maps_are_bound_only_from_the_procedural_detail_on() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Image>();
        let server = app.world().resource::<AssetServer>().clone();

        let classic = Cutaway::new(&server, Vec3::ZERO, SurfaceDetail::Classic);
        assert!(
            wall_maps(&classic)
                .into_iter()
                .all(|map| *map == Handle::default())
        );

        let mut shell = classic;
        shell.set_detail(&server, SurfaceDetail::Procedural);
        let paths = wall_maps(&shell).map(|map| map.path().map(|path| path.path().to_owned()));
        let expected = [
            assets::SURFACE_PAINTED_STEEL_ALBEDO,
            assets::SURFACE_PAINTED_STEEL_NORMAL,
            assets::SURFACE_PAINTED_STEEL_SURFACE,
            assets::HANGAR_SHELL_GRIME,
        ]
        .map(|path| Some(Path::new(path).to_owned()));
        assert_eq!(paths, expected);

        // A shell built procedural has them at once, and falling back to
        // classic keeps what is loaded (the pipeline just stops reading it).
        let built = Cutaway::new(&server, Vec3::ZERO, SurfaceDetail::Unfiltered);
        assert!(
            wall_maps(&built)
                .into_iter()
                .all(|map| *map != Handle::default())
        );
        let mut back = built;
        back.set_detail(&server, SurfaceDetail::Classic);
        assert_eq!(back.detail, SurfaceDetail::Classic);
    }

    /// The concrete maps' asset paths, `None` for one not held.
    fn concrete_paths(cutaway: &Cutaway) -> [Option<&Path>; 3] {
        [
            &cutaway.concrete_albedo,
            &cutaway.concrete_normal,
            &cutaway.concrete_surface,
        ]
        .map(|handle| handle.path().map(|path| path.path()))
    }

    #[test]
    fn the_concrete_set_is_bound_only_from_the_procedural_detail_on() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Image>();
        let server = app.world().resource::<AssetServer>().clone();
        let concrete = [
            assets::SURFACE_CONCRETE_ALBEDO,
            assets::SURFACE_CONCRETE_NORMAL,
            assets::SURFACE_CONCRETE_SURFACE,
        ]
        .map(|path| Some(Path::new(path)));

        let mut cutaway = Cutaway::new(&server, Vec3::ZERO, SurfaceDetail::Classic);
        assert_eq!(concrete_paths(&cutaway), [None; 3], "classic holds none");
        for detail in [SurfaceDetail::Procedural, SurfaceDetail::Unfiltered] {
            cutaway.set_detail(&server, detail);
            assert_eq!(cutaway.detail, detail);
            assert_eq!(concrete_paths(&cutaway), concrete, "{detail:?}");
        }
        cutaway.set_detail(&server, SurfaceDetail::Classic);
        assert_eq!(concrete_paths(&cutaway), [None; 3], "and lets go again");

        let built = Cutaway::new(&server, Vec3::ZERO, SurfaceDetail::Procedural);
        assert_eq!(concrete_paths(&built), concrete, "built procedural");
    }
}
