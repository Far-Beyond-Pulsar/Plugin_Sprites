//! The 2D level kind (`.level2d`) the level editor opens.
//!
//! The file is the level editor's own (objects, components, hierarchy,
//! properties, undo, saving); the kind gives it its extension, the view a 2D
//! world is edited in (looking straight along -Z, X right, Y up, panned and
//! zoomed, never turned: the editor's front orthographic view) and the
//! pipeline it runs. The pipeline is the one the plugin that ships pipelines
//! offers for the `world2d` role, so no pipeline path is named here.

use ui_level_editor::CameraMode;

/// The pipeline role a 2D world runs.
pub const WORLD2D_ROLE: &str = "world2d";

/// The file extension of a 2D level.
pub const EXTENSION: &str = sprites_component::LEVEL2D_EXTENSION;

/// The view a 2D level opens in.
pub fn camera_mode() -> CameraMode {
    CameraMode::Front
}

/// The pipeline a 2D level runs when its file names none. Empty when no
/// plugin offers one (the viewport then says the level has no pipeline).
pub fn render_pipeline() -> String {
    engine_backend::subsystems::render::helio_renderer::pipelines::pipeline_for_role(WORLD2D_ROLE)
        .unwrap_or_default()
}

/// The file type's icon.
pub fn icon() -> ui::IconName {
    ui::IconName::Map
}
