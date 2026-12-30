//! The layers of a 2D world: the sorting layers its `Sprite2DComponent`s are
//! on, and what the layers panel does to them. A layer is not an object of its
//! own: it is the sprites sharing a `sorting_layer`, so showing, hiding and
//! locking a layer sets that on the sprites' objects, and reordering swaps the
//! layer numbers of two neighbouring layers. Every operation is one undo step
//! ([`LayerEdit`]).

use engine_backend::scene::{SceneWorldExt, Visibility};
use pulsar_scenedb::World;
use sprites_component::{
    NamedLayer, SPRITE2D_CLASS_NAME, Sprite2DComponent, TILEMAP2D_CLASS_NAME, Tilemap2DComponent,
};
use ui_level_editor::LevelEditorState;
use ui_level_editor::commands::{CommandResult, SceneCommand, execute_command};
use ui_level_editor::extend::ExtensionCommand;
use ui_level_editor::scene_edit::{components, objects};

/// The range of `Sprite2DComponent::sorting_layer`.
const LAYER_RANGE: (i32, i32) = (-16_000, 16_000);

/// One sprite of the 2D world, as the layers see it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpriteRef {
    pub object_id: String,
    /// The component's index in its object's list.
    pub component_index: usize,
    pub layer: i32,
    pub visible: bool,
    pub locked: bool,
}

/// One row of the panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layer {
    pub number: i32,
    pub sprites: usize,
    /// Every sprite of the layer is shown.
    pub visible: bool,
    /// Every sprite of the layer is locked.
    pub locked: bool,
}

/// What the panel asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LayerOp {
    SetVisible(i32, bool),
    SetLocked(i32, bool),
    /// Exchange the numbers of two layers (moving one up or down).
    Swap(i32, i32),
    /// Put the sprites of these objects on a layer.
    Assign(Vec<String>, i32),
}

/// One write an operation makes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    Visible(String, bool),
    Locked(String, bool),
    Layer(String, usize, i32),
}

impl Change {
    pub fn object_id(&self) -> &str {
        match self {
            Self::Visible(id, _) | Self::Locked(id, _) | Self::Layer(id, _, _) => id,
        }
    }
}

/// The layers `sprites` are on and the ones the project names, the one drawn
/// in front first. A named layer with no sprite is listed, empty, so sprites
/// can be put on it.
pub fn layers_with_named(sprites: &[SpriteRef], named: &[NamedLayer]) -> Vec<Layer> {
    let mut all = layers(sprites);
    for layer in named {
        if all.iter().all(|l| l.number != layer.number) {
            all.push(Layer {
                number: layer.number,
                sprites: 0,
                visible: true,
                locked: false,
            });
        }
    }
    all.sort_by_key(|layer| std::cmp::Reverse(layer.number));
    all
}

/// The layers `sprites` are on, the one drawn in front first.
pub fn layers(sprites: &[SpriteRef]) -> Vec<Layer> {
    let mut layers: Vec<Layer> = Vec::new();
    for sprite in sprites {
        match layers.iter_mut().find(|layer| layer.number == sprite.layer) {
            Some(layer) => {
                layer.sprites += 1;
                layer.visible &= sprite.visible;
                layer.locked &= sprite.locked;
            }
            None => layers.push(Layer {
                number: sprite.layer,
                sprites: 1,
                visible: sprite.visible,
                locked: sprite.locked,
            }),
        }
    }
    layers.sort_by_key(|layer| std::cmp::Reverse(layer.number));
    layers
}

/// The layer in front of every sprite, for a new one.
pub fn new_layer_number(sprites: &[SpriteRef]) -> i32 {
    sprites
        .iter()
        .map(|sprite| sprite.layer)
        .max()
        .map_or(0, |top| top.saturating_add(1).min(LAYER_RANGE.1))
}

/// The writes `op` makes over `sprites`: only what differs.
pub fn changes(sprites: &[SpriteRef], op: &LayerOp) -> Vec<Change> {
    let mut changes: Vec<Change> = Vec::new();
    for sprite in sprites {
        let id = || sprite.object_id.clone();
        let change = match op {
            LayerOp::SetVisible(layer, visible) => (sprite.layer == *layer
                && sprite.visible != *visible)
                .then(|| Change::Visible(id(), *visible)),
            LayerOp::SetLocked(layer, locked) => (sprite.layer == *layer
                && sprite.locked != *locked)
                .then(|| Change::Locked(id(), *locked)),
            LayerOp::Swap(a, b) => {
                let to = if sprite.layer == *a {
                    Some(*b)
                } else if sprite.layer == *b {
                    Some(*a)
                } else {
                    None
                };
                to.filter(|to| *to != sprite.layer)
                    .map(|to| Change::Layer(id(), sprite.component_index, to))
            }
            LayerOp::Assign(ids, layer) => {
                let layer = (*layer).clamp(LAYER_RANGE.0, LAYER_RANGE.1);
                (ids.contains(&sprite.object_id) && sprite.layer != layer)
                    .then(|| Change::Layer(id(), sprite.component_index, layer))
            }
        };
        // An object with several sprites on one layer is written once.
        if let Some(change) = change
            && !changes.contains(&change)
        {
            changes.push(change);
        }
    }
    changes
}

/// Every 2D sprite and tilemap of the level.
pub fn sprites(world: &World) -> Vec<SpriteRef> {
    let mut found: Vec<_> = world
        .query::<&Sprite2DComponent>()
        .map(|(instance, sprite)| (instance, sprite.sorting_layer))
        .collect();
    found.extend(
        world
            .query::<&Tilemap2DComponent>()
            .map(|(instance, tilemap)| (instance, tilemap.sorting_layer)),
    );
    let mut sprites: Vec<SpriteRef> = found
        .into_iter()
        .filter_map(|(instance, layer)| {
            let owner = pulsar_scene_model::attachments::owner_of(world, instance)?;
            let component_index = pulsar_scene_model::attachments::instances(world, owner)
                .iter()
                .position(|entity| *entity == instance)?;
            let visibility = world.get::<Visibility>(owner)?;
            Some(SpriteRef {
                object_id: world.stable_id_of(owner)?.to_string(),
                component_index,
                layer,
                visible: visibility.visible,
                locked: visibility.locked,
            })
        })
        .collect();
    sprites
        .sort_by(|a, b| (&a.object_id, a.component_index).cmp(&(&b.object_id, b.component_index)));
    sprites
}

/// The class of the sorted component at `index` of the object `id`.
fn class_of(world: &World, id: &str, index: usize) -> &'static str {
    let tilemap = world
        .entity_for(id)
        .and_then(|owner| {
            pulsar_scene_model::attachments::instances(world, owner)
                .get(index)
                .copied()
        })
        .is_some_and(|instance| world.get::<Tilemap2DComponent>(instance).is_some());
    if tilemap {
        TILEMAP2D_CLASS_NAME
    } else {
        SPRITE2D_CLASS_NAME
    }
}

/// A layer operation as one undo step.
pub struct LayerEdit(pub LayerOp);

impl LayerEdit {
    /// Run `op` through the command path; no undo entry when it changes
    /// nothing.
    pub fn run(state: &mut LevelEditorState, op: LayerOp) -> CommandResult {
        let nothing = changes(&sprites(&state.scene.world()), &op).is_empty();
        if nothing {
            return CommandResult::noop("The layer already is like that");
        }
        execute_command(state, SceneCommand::Extension(Box::new(Self(op))))
    }
}

impl ExtensionCommand for LayerEdit {
    fn label(&self) -> String {
        rust_i18n::t!("Sprites.Layers.Edit").to_string()
    }

    fn scope(&self, world: &World) -> Vec<String> {
        let mut ids: Vec<String> = changes(&sprites(world), &self.0)
            .iter()
            .map(|change| change.object_id().to_string())
            .collect();
        ids.dedup();
        ids
    }

    fn apply(self: Box<Self>, state: &mut LevelEditorState) -> CommandResult {
        let changes = changes(&sprites(&state.scene.world()), &self.0);
        let mut ids: Vec<String> = Vec::new();
        for change in changes {
            let written = {
                let mut world = state.scene.world_mut();
                match &change {
                    Change::Visible(id, visible) => objects::set_visible(&mut world, id, *visible),
                    Change::Locked(id, locked) => objects::set_locked(&mut world, id, *locked),
                    Change::Layer(id, index, layer) => {
                        let class = class_of(&world, id, *index);
                        components::update_live_component_property(
                            &mut world,
                            id,
                            class,
                            *index,
                            "sorting_layer",
                            Box::new(*layer),
                        )
                        .is_ok()
                    }
                }
            };
            let id = change.object_id().to_string();
            if written && !ids.contains(&id) {
                ids.push(id);
            }
        }
        if ids.is_empty() {
            return CommandResult::noop("No sprite could be changed");
        }
        state.scene.bump_revision(true);
        CommandResult::ok(ids)
    }

    fn describe(&self) -> String {
        format!("LayerEdit({:?})", self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sprite(id: &str, layer: i32, visible: bool, locked: bool) -> SpriteRef {
        SpriteRef {
            object_id: id.to_string(),
            component_index: 0,
            layer,
            visible,
            locked,
        }
    }

    fn level() -> Vec<SpriteRef> {
        vec![
            sprite("a", 0, true, false),
            sprite("b", 2, false, true),
            sprite("c", 0, false, false),
        ]
    }

    #[test]
    fn layers_are_listed_front_first_with_their_state() {
        assert_eq!(
            layers(&level()),
            [
                Layer {
                    number: 2,
                    sprites: 1,
                    visible: false,
                    locked: true
                },
                Layer {
                    number: 0,
                    sprites: 2,
                    visible: false,
                    locked: false
                },
            ]
        );
        assert_eq!(new_layer_number(&level()), 3);
        assert_eq!(new_layer_number(&[]), 0);
    }

    #[test]
    fn named_layers_are_listed_even_when_empty() {
        let named = sprites_component::parse_sorting_layers("Back=-5, Mid=0");
        let listed: Vec<_> = layers_with_named(&level(), &named)
            .iter()
            .map(|l| (l.number, l.sprites))
            .collect();
        assert_eq!(listed, [(2, 1), (0, 2), (-5, 0)]);
    }

    #[test]
    fn show_and_lock_write_only_the_sprites_that_differ() {
        assert_eq!(
            changes(&level(), &LayerOp::SetVisible(0, true)),
            [Change::Visible("c".into(), true)]
        );
        assert_eq!(
            changes(&level(), &LayerOp::SetLocked(2, true)),
            [] as [Change; 0]
        );
    }

    #[test]
    fn moving_a_layer_swaps_it_with_its_neighbour() {
        assert_eq!(
            changes(&level(), &LayerOp::Swap(0, 2)),
            [
                Change::Layer("a".into(), 0, 2),
                Change::Layer("b".into(), 0, 0),
                Change::Layer("c".into(), 0, 2),
            ]
        );
    }

    #[test]
    fn assigning_moves_the_selection_within_the_layer_range() {
        assert_eq!(
            changes(
                &level(),
                &LayerOp::Assign(vec!["a".into(), "zz".into()], 99_999)
            ),
            [Change::Layer("a".into(), 0, 16_000)]
        );
    }
}
