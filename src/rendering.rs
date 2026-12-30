//! What the sprites plugin registers for a game that draws (and the editor). A
//! dedicated server is built without it.

use engine_backend::scene::helio_bridge::SceneRowsRegistration;
use engine_backend::subsystems::render::RenderFeatureRegistration;
use helio_component::asset_component::AssetReloadRegistration;
use helio_component::texture_assets::TextureBindingRegistration;
use ui_types_common::AssetKind;

/// The overlay's settings from the project's `sprites` settings.
fn configure_renderer(config: helio::RendererConfig) -> helio::RendererConfig {
    use engine_backend::subsystems::render::helio_renderer::project_settings;
    config.with_feature(helio_pass_sprite_batch::SpriteSettings::from_settings(
        &project_settings::resolved(&helio_pass_sprite_batch::SPRITES),
    ))
}

/// The tile set files' kind for hot reload.
const TILE_SET_FILES: &str = sprites_component::TILE_SET_ASSET_KIND;

pub(crate) fn build(p: &mut pulsar_plugins::PluginBuilder) {
    // A saved tile set reloads in every scene using it.
    p.add(engine_fs::watchers::AssetChangeKind {
        origin: p.origin(),
        id: "sprites.tile_set_files",
        kind_of: |path| {
            sprites_component::is_tile_set_file(path)
                .then(|| AssetKind::Custom(TILE_SET_FILES.into()))
        },
    });
    p.add(AssetReloadRegistration {
        origin: p.origin(),
        name: "sprites.tile_sets.reload",
        kind: AssetKind::Custom(String::from(TILE_SET_FILES)),
        sources_for_file: sprites_component::sources_for_file,
    });

    // Sprite culling, batching and the 2D overlay.
    p.add(RenderFeatureRegistration {
        origin: p.origin(),
        features: sprites_component::render_features,
        configure: configure_renderer,
    });

    // The project's `sprites` settings group.
    p.add(
        pulsar_settings::project::rendering::SettingsGroupRegistration {
            origin: p.origin(),
            group: &helio_pass_sprite_batch::SPRITES,
        },
    );

    // The sprites' source rows and the join that places them by their owners
    // as the overlay's rows.
    p.add(SceneRowsRegistration {
        origin: p.origin(),
        name: "sprites.rows",
        register_columns: sprites_component::register_columns,
        derivation: Some(sprites_component::derivation),
    });

    // A sprite takes in its loaded image.
    p.add(TextureBindingRegistration {
        origin: p.origin(),
        name: "sprites.textures",
        register: sprites_component::register_texture_binding,
    });
}
