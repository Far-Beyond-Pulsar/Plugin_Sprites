//! Names for the sorting layers of a 2D world. A layer is still the number a
//! `Sprite2DComponent` holds in `sorting_layer`; the project names the numbers
//! it uses (Project Settings, "Sprite Sorting Layers"), and editors show the
//! name.

use engine_state::settings::{ConfigManager, FieldType, NS_PROJECT, NamespaceSchema, SchemaEntry};

/// The project settings owner.
pub const SORTING_LAYER_SETTINGS_OWNER: &str = "sprite_layers";
const LAYERS: &str = "sorting_layers";
/// The layers of a project that names none.
const DEFAULT_LAYERS: &str = "Background=-100, Default=0, Foreground=100";

/// A named sorting layer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NamedLayer {
    pub name: String,
    pub number: i32,
}

/// The layers `text` lists, as `Name=number` pairs separated by commas; a
/// higher number draws in front. A pair that is not one, or that repeats a
/// number, is left out.
pub fn parse_sorting_layers(text: &str) -> Vec<NamedLayer> {
    let mut layers: Vec<NamedLayer> = Vec::new();
    for pair in text.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        let named = pair.split_once('=').and_then(|(name, number)| {
            let name = name.trim();
            let number = number.trim().parse::<i32>().ok()?;
            (!name.is_empty()).then(|| NamedLayer {
                name: name.to_string(),
                number,
            })
        });
        match named {
            Some(layer) if layers.iter().all(|l| l.number != layer.number) => layers.push(layer),
            Some(layer) => tracing::warn!(
                "sprites: sorting layer `{}` repeats number {}",
                layer.name,
                layer.number
            ),
            None => tracing::warn!("sprites: `{pair}` is not a sorting layer (Name=number)"),
        }
    }
    layers
}

/// The project's named layers; the standard three while it names none.
pub fn project_sorting_layers() -> Vec<NamedLayer> {
    let text = engine_state::settings::global_config()
        .get(NS_PROJECT, SORTING_LAYER_SETTINGS_OWNER, LAYERS)
        .ok()
        .and_then(|v| v.as_str().ok().map(str::to_owned))
        .filter(|text| !text.trim().is_empty());
    parse_sorting_layers(text.as_deref().unwrap_or(DEFAULT_LAYERS))
}

/// Register the `project.sprite_layers` settings (the plugin root submits it).
pub fn register_sorting_layer_settings(config: &'static ConfigManager) {
    let schema = NamespaceSchema::new(
        "Sprite Sorting Layers",
        "The names of the 2D world's sorting layers",
    )
    .setting(
        LAYERS,
        SchemaEntry::new(
            "Sorting layers as Name=number, comma-separated. A higher number draws in front",
            DEFAULT_LAYERS,
        )
        .label("Sorting Layers")
        .page("Sorting")
        .field_type(FieldType::TextInput {
            placeholder: Some(DEFAULT_LAYERS.to_string()),
            multiline: false,
        }),
    );
    let _ = config.register(NS_PROJECT, SORTING_LAYER_SETTINGS_OWNER, schema);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layers_are_name_number_pairs_and_the_rest_is_left_out() {
        let layers = parse_sorting_layers("Sky=-10, Ground = 0, bad, =3, Again=0, UI=200");
        let got: Vec<_> = layers.iter().map(|l| (l.name.as_str(), l.number)).collect();
        assert_eq!(got, [("Sky", -10), ("Ground", 0), ("UI", 200)]);
        assert_eq!(parse_sorting_layers(DEFAULT_LAYERS).len(), 3);
    }
}
