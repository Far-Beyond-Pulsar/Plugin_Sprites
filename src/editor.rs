//! What the sprites plugin registers for the editor (the `editor` feature):
//! its level editor entries.

use sprites_editor::{labels, level_editor, level2d, tile_paint, tile_set_editor};
use ui_level_editor::extend::{
    CreateEntry, LevelComponentSection, LevelKindRegistration, ToolModeRegistration,
};

/// Everything the sprites plugin registers for the editor.
pub(crate) fn build(p: &mut pulsar_plugins::PluginBuilder) {
    // Packaging cooks a tile set as a Nebula job.
    p.add(tile_set_editor::cook_builder(p.origin()));
    // ── Level editor ────────────────────────────────────────────────────────

    // The 2D level: a `.level2d` the level editor opens in the front
    // orthographic view, running the 2D world's pipeline. Its picker offers
    // the front view only, and a new file starts with a camera.
    p.add(LevelKindRegistration {
        origin: p.origin(),
        id: "sprites.level2d",
        extension: level2d::EXTENSION,
        display_name: labels::level_type_name,
        icon: level2d::icon,
        color: 0xA78BFA,
        camera_mode: level2d::camera_mode,
        camera_modes: level2d::camera_modes,
        default_objects: level2d::default_objects,
        render_pipeline: level2d::render_pipeline,
        level_components: &[sprites_component::WORLD2D_CLASS_NAME],
        build_panels: sprites_editor::layers_panel::build_panels,
    });

    // The hierarchy's quick-add: a default sprite at the centre of the view.
    p.add(CreateEntry {
        origin: p.origin(),
        id: "sprite",
        menu_label: None,
        environment_label: None,
        quick_add: Some(level_editor::QUICK_ADD),
        offered: None,
        order: 500,
        create: level_editor::create_default_sprite,
    });

    // A sprite of the 2D world, at its origin.
    p.add(CreateEntry {
        origin: p.origin(),
        id: "sprite2d",
        menu_label: Some(level_editor::sprite2d_menu_label),
        environment_label: None,
        quick_add: Some(level_editor::QUICK_ADD_2D),
        offered: None,
        order: 501,
        create: level_editor::create_default_sprite2d,
    });

    // A tilemap, the mode that paints it and the editor of the tile sets it
    // is painted with.
    p.add(CreateEntry {
        origin: p.origin(),
        id: "tilemap2d",
        menu_label: Some(level_editor::tilemap2d_menu_label),
        environment_label: None,
        quick_add: None,
        offered: None,
        order: 502,
        create: level_editor::create_tilemap2d,
    });
    p.add(ToolModeRegistration {
        origin: p.origin(),
        id: "sprites.tile_paint",
        order: 16,
        make: || Box::new(tile_paint::TilePaintMode),
    });
    p.add(ToolModeRegistration {
        origin: p.origin(),
        id: "sprites.tile_paint_start",
        order: 16,
        make: || Box::new(tile_paint::TilePaintStart),
    });
    p.add(plugin_manager::PluginEditorProvider {
        origin: p.origin(),
        id: tile_set_editor::TILE_SET_PROVIDER_ID,
        create: tile_set_editor::TileSetEditorProvider::create,
    });

    // World Settings' 2D World section (2D levels only): the level's
    // background colour and grid, or a button that adds them.
    p.add(LevelComponentSection {
        origin: p.origin(),
        title: labels::world2d_title,
        sidebar_title: labels::world2d_title,
        sidebar_missing: labels::world2d_sidebar_missing,
        order: 100,
        class_name: sprites_component::WORLD2D_CLASS_NAME,
        find: sprites_component::level_world2d,
        missing_note: labels::world2d_missing_note,
        create_label: labels::set_world2d,
        create: level_editor::create_world2d,
        describe: level_editor::describe_world2d,
    });
}
