//! A 2D sprite is picked by its quad (the sprites' `PickRegistration`): the
//! box around the object's enabled sprites, hidden objects never. The image
//! is not loaded in a test, so the sprite's ray test answers nothing and the
//! box decides, as it did on the registration this replaced; the alpha test
//! itself is unit-tested in the component crate (`sprite2d::pick`).

// The plugin as a game links it: its root, with every registration.
use sprites_plugin as _;

use engine_backend::scene::{SceneWorldExt, SpawnObject, TransformValue, Visibility};
use engine_backend::subsystems::render::helio_renderer::SceneInteraction;
use glam::{DVec3, Vec3};
use pulsar_scenedb::World;
use sprites_component::Sprite2DComponent;

fn spawn_sprite(world: &mut World, position: [f64; 3], size: [f32; 2]) -> pulsar_scenedb::Entity {
    let owner =
        world
            .spawn_object(SpawnObject::new("sprite").with_id("sprite").with_transform(
                TransformValue {
                    position,
                    ..Default::default()
                },
            ))
            .unwrap();
    let mut sprite = Sprite2DComponent::default();
    sprite.width = size[0];
    sprite.height = size[1];
    pulsar_world_registry::attach_value(world, owner, sprite).unwrap();
    owner
}

#[test]
fn a_sprite_is_picked_by_its_quad_and_a_ray_beside_it_misses() {
    let mut world = World::new();
    spawn_sprite(&mut world, [0.0, 0.0, -10.0], [4.0, 4.0]);
    let interaction = SceneInteraction::default();
    // The quad is 4 x 4 about the object at (0, 0, -10): a ray toward a point
    // 1.9 from its centre is picked, one 2.1 out (past its edge) is not.
    assert_eq!(
        interaction.pick(&world, DVec3::ZERO, Vec3::new(1.9, 0.0, -10.0)),
        Some("sprite".into())
    );
    assert_eq!(
        interaction.pick(&world, DVec3::ZERO, Vec3::new(2.1, 0.0, -10.0)),
        None
    );
}

#[test]
fn a_hidden_sprite_is_not_picked() {
    let mut world = World::new();
    let entity = spawn_sprite(&mut world, [0.0, 0.0, -10.0], [4.0, 4.0]);
    world.insert(
        entity,
        Visibility {
            visible: false,
            locked: false,
        },
    );
    assert_eq!(
        SceneInteraction::default().pick(&world, DVec3::ZERO, Vec3::new(0.0, 0.0, -10.0)),
        None
    );
}

#[test]
fn a_disabled_sprite_is_not_picked() {
    let mut world = World::new();
    let owner = spawn_sprite(&mut world, [0.0, 0.0, -10.0], [4.0, 4.0]);
    // The instance the sprite lives on, disabled as the inspector disables a
    // component: an enabled-components query no longer sees it.
    let instance = pulsar_world_registry::pulsar_scene_model::attachments::instances(&world, owner)
        .first()
        .copied()
        .unwrap();
    pulsar_world_registry::pulsar_scene_model::attachments::set_enabled(
        &mut world, instance, false,
    );
    assert_eq!(
        SceneInteraction::default().pick(&world, DVec3::ZERO, Vec3::new(0.0, 0.0, -10.0)),
        None,
        "a disabled component is not picked"
    );
}
