//! Placing 2D sprites (#1060) in the level editor: the hierarchy's quick-add
//! button, which the plugin's root crate registers through the level
//! editor's extension points (`ui_level_editor::extend::CreateEntry`).
//!
//! A sprite is an object holding a `SpriteComponent`. It draws over the 3D
//! scene in a 2D screen space of its own (1 unit = 1 pixel, origin at the
//! centre of the view, Y up): its owner's X and Y place it, the owner's
//! roll turns it, and its `z_index` orders it among sprites. Moving,
//! turning and scaling the object (gizmo or transform fields) moves the
//! sprite; the 3D camera does not.

use sprites_component::{Sprite2DComponent, SpriteComponent, Tilemap2DComponent, World2DComponent};
use ui_level_editor::LevelEditorState;
use ui_level_editor::commands::{CommandResult, TypedComponent};
use ui_level_editor::extend::add_object;
use ui_level_editor::scene_edit::{ObjectType, Transform};

/// Name of the objects [`create_sprite`] adds.
pub const SPRITE_OBJECT_NAME: &str = "Sprite";

/// Add a sprite at the 2D `position` (pixels from the centre of the view)
/// as one undoable command: an object named [`SPRITE_OBJECT_NAME`] holding
/// `sprite`. The new object is selected.
pub fn create_sprite(
    state: &mut LevelEditorState,
    position: [f32; 2],
    sprite: SpriteComponent,
) -> CommandResult {
    add_object(
        state,
        SPRITE_OBJECT_NAME,
        ObjectType::Empty,
        Transform {
            position: [f64::from(position[0]), f64::from(position[1]), 0.0],
            ..Transform::default()
        },
        vec![TypedComponent::new(sprite)],
    )
}

/// Name of the objects [`create_sprite2d`] adds.
pub const SPRITE2D_OBJECT_NAME: &str = "Sprite 2D";

/// Add a sprite of a 2D world at `position` (world units) as one undoable
/// command: an object named [`SPRITE2D_OBJECT_NAME`] holding `sprite`.
pub fn create_sprite2d(
    state: &mut LevelEditorState,
    position: [f32; 2],
    sprite: Sprite2DComponent,
) -> CommandResult {
    add_object(
        state,
        SPRITE2D_OBJECT_NAME,
        ObjectType::Empty,
        Transform {
            position: [f64::from(position[0]), f64::from(position[1]), 0.0],
            ..Transform::default()
        },
        vec![TypedComponent::new(sprite)],
    )
}

/// The 2D quick-add button: its icon and tooltip.
pub const QUICK_ADD_2D: (fn() -> ui::IconName, fn() -> String) =
    (|| ui::IconName::Image, crate::labels::add_world2d_sprite);

/// The Add menu's label of a 2D world sprite.
pub fn sprite2d_menu_label() -> String {
    rust_i18n::t!("Sprites.Menu.World2DSprite").to_string()
}

/// What the 2D quick-add does: a default sprite at the origin of the world.
pub fn create_default_sprite2d(state: &mut LevelEditorState) -> CommandResult {
    create_sprite2d(state, [0.0, 0.0], Sprite2DComponent::default())
}

/// Name of the objects [`create_tilemap2d`] adds.
pub const TILEMAP2D_OBJECT_NAME: &str = "Tilemap";

/// The Add menu's label of a tilemap.
pub fn tilemap2d_menu_label() -> String {
    rust_i18n::t!("Sprites.Menu.Tilemap").to_string()
}

/// Add an empty tilemap at the origin of the world, as one undoable command,
/// and select it.
pub fn create_tilemap2d(state: &mut LevelEditorState) -> CommandResult {
    add_object(
        state,
        TILEMAP2D_OBJECT_NAME,
        ObjectType::Empty,
        Transform::default(),
        vec![TypedComponent::new(Tilemap2DComponent::default())],
    )
}

/// The hierarchy's quick-add button: its icon and tooltip.
pub const QUICK_ADD: (fn() -> ui::IconName, fn() -> String) =
    (|| ui::IconName::Image, crate::labels::add_sprite);

/// What the quick-add button does: a default sprite at the centre of the
/// view.
pub fn create_default_sprite(state: &mut LevelEditorState) -> CommandResult {
    create_sprite(state, [0.0, 0.0], SpriteComponent::default())
}

/// Name of the object [`create_world2d`] adds.
pub const WORLD2D_OBJECT_NAME: &str = "2D World";

/// Add the 2D level's settings (background colour and grid): an object named
/// [`WORLD2D_OBJECT_NAME`] holding a default `World2DComponent`, as one
/// undoable command, and select it.
pub fn create_world2d(state: &mut LevelEditorState) -> CommandResult {
    add_object(
        state,
        WORLD2D_OBJECT_NAME,
        ObjectType::Empty,
        Transform::default(),
        vec![TypedComponent::new(World2DComponent::default())],
    )
}

/// The World Settings section's line about the settings on `object`, `enabled`
/// or not.
pub fn describe_world2d(object: &str, enabled: bool) -> String {
    if enabled {
        rust_i18n::t!("Sprites.World2D.Settings", object = object).to_string()
    } else {
        rust_i18n::t!("Sprites.World2D.Disabled", object = object).to_string()
    }
}
