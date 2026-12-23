//! What the sprites plugin registers for a game that draws (and the editor). A
//! dedicated server is built without it.

use engine_backend::scene::helio_bridge::SceneRowsRegistration;
use engine_backend::subsystems::render::RenderFeatureRegistration;
use helio_component::texture_assets::TextureBindingRegistration;

/// The overlay's settings from the project's `sprites` settings.
fn configure_renderer(config: helio::RendererConfig) -> helio::RendererConfig {
    use engine_backend::subsystems::render::helio_renderer::project_settings;
    config.with_feature(helio_pass_sprite_batch::SpriteSettings::from_settings(
        &project_settings::resolved(&helio_pass_sprite_batch::SPRITES),
    ))
}

pub(crate) fn build(p: &mut pulsar_plugins::PluginBuilder) {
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
