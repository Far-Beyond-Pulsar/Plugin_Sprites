//! What the sprites plugin registers for a game (and the editor): every
//! runtime contribution, grouped by the engine seam it plugs into.

use engine_backend::scene::helio_bridge::SceneRowsRegistration;
use engine_backend::scene::{ClassSpec, ComponentsBuilder};
use engine_backend::subsystems::render::RenderFeatureRegistration;
use helio_component::texture_assets::TextureBindingRegistration;
use sprites_component::SpriteComponent;

/// The overlay's settings from the project's `sprites` settings.
fn configure_renderer(config: helio::RendererConfig) -> helio::RendererConfig {
    use engine_backend::subsystems::render::helio_renderer::project_settings;
    config.with_feature(helio_pass_sprite_batch::SpriteSettings::from_settings(
        &project_settings::resolved(&helio_pass_sprite_batch::SPRITES),
    ))
}

/// Everything the sprites plugin registers for a game.
pub(crate) fn build(p: &mut pulsar_plugins::PluginBuilder) {
    // ── Component classes ───────────────────────────────────────────────────

    p.components()
        .class::<SpriteComponent>(ClassSpec::default());
    p.components()
        .class::<sprites_component::Sprite2DComponent>(ClassSpec {
            systems: &[sprites_component::animate::ANIMATE],
            ..ClassSpec::default()
        });
    p.components()
        .class::<sprites_component::World2DComponent>(ClassSpec::default());

    // What a new component's texture choice starts as: the project's.
    p.add(pulsar_settings::project::ProjectSettingsRegistration {
        origin: p.origin(),
        name: "sprites.textures_settings",
        register: sprites_component::register_texture_settings,
    });
    p.add(helio_component::asset_component::NewComponentRegistration {
        origin: p.origin(),
        class_name: sprites_component::SPRITE_CLASS_NAME,
        seed: sprites_component::seed_new,
    });
    p.add(helio_component::asset_component::NewComponentRegistration {
        origin: p.origin(),
        class_name: sprites_component::SPRITE2D_CLASS_NAME,
        seed: sprites_component::seed_new_sprite2d,
    });

    // Picking, framing and box selection of 2D sprites in the viewport: a sprite
    // is picked by its quad (the box is the hit; there is no triangle test).
    // A 2D world is played looking straight at it, not flown through.
    p.add(engine_backend::scene::level_view::LevelView {
        origin: p.origin(),
        extension: sprites_component::LEVEL2D_EXTENSION,
        orthographic_half_height: 10.0,
    });
    p.add(
        engine_backend::subsystems::render::helio_renderer::PickRegistration {
            origin: p.origin(),
            name: "sprites2d",
            shape: |world, object| {
                sprites_component::sprite2d_local_bounds(world, object).map(|(min, max)| {
                    engine_backend::subsystems::render::helio_renderer::PickShape::Custom {
                        min,
                        max,
                    }
                })
            },
            hit: Some(sprites_component::pick::sprite2d_hit),
            triangles: None,
            sub_objects: None,
        },
    );

    // ── Rendering ───────────────────────────────────────────────────────────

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

    // ── Assets ──────────────────────────────────────────────────────────────

    // A sprite takes in its loaded image.
    p.add(TextureBindingRegistration {
        origin: p.origin(),
        name: "sprites.textures",
        register: sprites_component::register_texture_binding,
    });
}

#[cfg(test)]
mod tests {
    use engine_backend::subsystems::render::helio_renderer::render_features;

    #[test]
    fn registers_its_feature() {
        let features = render_features::plugin_features();
        assert!(
            features.ids().contains(&"helio.sprites2d"),
            "features: {:?}",
            features.ids()
        );
    }

    #[test]
    fn registers_under_its_class_name() {
        assert_eq!(
            pulsar_world_registry::component_id_for_class(sprites_component::SPRITE_CLASS_NAME),
            Some(pulsar_scenedb::component_id::<
                sprites_component::SpriteComponent,
            >())
        );
    }

    /// Every registration of the plugin names this root, so it resolves to
    /// the plugin's id.
    #[test]
    fn every_registration_resolves_to_the_plugin() {
        let ours: Vec<_> = pulsar_plugins::contributions()
            .into_iter()
            .filter(|summary| summary.origin == pulsar_plugins::origin!())
            .collect();
        assert!(
            ours.iter()
                .any(|summary| summary.category == "component.class")
        );
        for summary in &ours {
            assert_eq!(
                pulsar_plugins::plugin_of(summary.origin).map(|plugin| plugin.id.as_str()),
                Some("pulsar.sprites"),
                "{summary:?}"
            );
        }
    }
}
