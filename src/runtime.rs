//! What the sprites plugin registers for a game (and the editor): every
//! runtime contribution, grouped by the engine seam it plugs into.

use engine_backend::scene::{ClassSpec, ComponentsBuilder};
use sprites_component::SpriteComponent;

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
    // The names of the 2D world's sorting layers.
    p.add(pulsar_settings::project::ProjectSettingsRegistration {
        origin: p.origin(),
        name: "sprites.sorting_layer_settings",
        register: sprites_component::register_sorting_layer_settings,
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
    p.add(engine_backend::scene::pick::PickRegistration {
        origin: p.origin(),
        name: "sprites2d",
        shape: |world, object| {
            sprites_component::sprite2d_local_bounds(world, object)
                .map(|(min, max)| engine_backend::scene::pick::PickShape::Custom { min, max })
        },
        // What a ray meets of a sprite is where its image is drawn. A server
        // holds no image: a sprite is its box there.
        #[cfg(feature = "gpu")]
        hit: Some(|world, object, ray| {
            sprites_component::pick::sprite2d_hit(world, object, ray.origin, ray.direction)
                .map(engine_backend::scene::pick::RayTest::Done)
        }),
        #[cfg(not(feature = "gpu"))]
        hit: None,
        triangles: None,
        sub_objects: None,
    });

    #[cfg(feature = "gpu")]
    crate::rendering::build(p);
}

#[cfg(test)]
mod tests {
    #[cfg(feature = "gpu")]
    use engine_backend::subsystems::render::helio_renderer::render_features;

    #[cfg(feature = "gpu")]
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

    /// What other plugins use of a sprite is there, with the types they were
    /// told.
    #[test]
    fn the_sprite_api_resolves() {
        assert!(sprites_api::Sprite::resolve().is_some());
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
