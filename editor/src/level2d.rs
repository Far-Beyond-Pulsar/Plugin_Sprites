//! The 2D level kind (`.level2d`) the level editor opens.
//!
//! The file is the level editor's own (objects, components, hierarchy,
//! properties, undo, saving); the kind gives it its extension, the view a 2D
//! world is edited in (looking straight along -Z, X right, Y up, panned and
//! zoomed, never turned: the editor's front orthographic view), the camera
//! modes its picker offers (the front view only: the 3D views look at the
//! plane edge-on), the objects a new file starts with (a camera, so a played
//! level has a view) and the pipeline it runs. The pipeline is the one the
//! plugin that ships pipelines offers for the `world2d` role, so no pipeline
//! path is named here.

use ui_level_editor::CameraMode;

/// The pipeline role a 2D world runs.
pub const WORLD2D_ROLE: &str = "world2d";

/// The file extension of a 2D level.
pub const EXTENSION: &str = sprites_component::LEVEL2D_EXTENSION;

/// Half the visible height in metres the starter camera shows: the same the
/// level's played view starts at (`engine_backend`'s `LevelView` for the
/// extension).
pub const ORTHOGRAPHIC_HALF_HEIGHT: f32 = 10.0;

/// The view a 2D level opens in.
pub fn camera_mode() -> CameraMode {
    CameraMode::Front
}

/// The camera modes a 2D level's picker offers: the front view only. The 3D
/// views (perspective, the free orthographic, top and side) look at the
/// world's plane edge-on or through it, which a 2D world is not edited in.
pub fn camera_modes() -> &'static [CameraMode] {
    &[CameraMode::Front]
}

/// The objects a new `.level2d` starts with: one camera looking straight at
/// the world's plane (X right, Y up), orthographic so a played level has the
/// view it is edited with. The component's data comes from the component
/// itself, so the file's schema is the class's.
pub fn default_objects() -> serde_json::Value {
    use ui_level_editor::scene_edit::{ObjectType, Transform};

    let mut camera = helio_component::components::CameraComponent::default();
    camera.projection = helio_component::components::CameraProjectionKind::Orthographic;
    camera.orthographic_size = ORTHOGRAPHIC_HALF_HEIGHT;
    let data = serde_json::to_value(&camera).expect("a camera component always serializes");
    let object = ui_level_editor::SceneObjectData {
        id: "camera".to_owned(),
        name: "Camera".to_owned(),
        object_type: ObjectType::Camera,
        transform: Transform::default(),
        visible: true,
        locked: false,
        parent: None,
        children: vec![],
        scene_path: "Camera".to_owned(),
        props: Default::default(),
        component_instances: Some(serde_json::json!([
            {
                "index": 0,
                "class_name": helio_component::components::CAMERA_CLASS_NAME,
                "enabled": true,
                "data": data,
            }
        ])),
    };
    serde_json::to_value(vec![object]).expect("a level object always serializes")
}

/// The pipeline a 2D level runs when its file names none. Empty when no
/// plugin offers one (the viewport then says the level has no pipeline).
pub fn render_pipeline() -> String {
    engine_backend::subsystems::render::helio_renderer::pipelines::pipeline_for_role(WORLD2D_ROLE)
        .unwrap_or_default()
}

/// Whether the open level runs the 2D world's pipeline, the one that draws
/// tilemaps and 2D sprites. A 3D level draws neither, though its tilemaps can
/// still be painted. `true` while the level is being read and nobody knows yet.
pub fn draws_2d_world(state: &ui_level_editor::LevelEditorState) -> bool {
    use engine_backend::subsystems::render::helio_renderer::pipelines::migrate_pipeline_id;
    state
        .scene
        .render_pipeline()
        .is_none_or(|named| named.map(migrate_pipeline_id).unwrap_or_default() == render_pipeline())
}

/// The file type's icon.
pub fn icon() -> ui::IconName {
    ui::IconName::Map
}
