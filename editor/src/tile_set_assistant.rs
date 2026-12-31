//! What an assistant and other tools need to read and write `.tileset` files
//! ([`AssetFormat`]): how one is laid out, and what is wrong with one.

use helio_component::subsystems::resolve_asset_path;
use plugin_editor_api::{
    AssetEditor, AssetFile, AssetFormat, AssetProblem, CheckedAsset, ProblemLevel,
};
use serde_json::{Value, json};
use sprites_component::{TILE_SET_EXTENSION, TILE_SET_MAX_TEXELS, TileSet};

use crate::tile_set_editor::TileSetEditor;

/// The format, for the plugin's registrations.
pub fn format(origin: &'static str) -> AssetFormat {
    AssetFormat {
        origin,
        extension: TILE_SET_EXTENSION,
        title: "Tile set",
        summary: "An image cut into equal tiles that a 2D tilemap is painted with, and which of them are solid.",
        describe,
        check,
        editor: Some(AssetEditor::of::<TileSetEditor>()),
    }
}

/// Every field, with what it means.
const MEANINGS: &[(&str, &str)] = &[
    (
        "image",
        "The image, by its path in the project. Empty: none yet.",
    ),
    ("tile_width", "A tile's width in pixels of the image."),
    ("tile_height", "A tile's height in pixels of the image."),
    ("margin", "Pixels around the whole grid."),
    ("spacing", "Pixels between neighbouring tiles."),
    (
        "solid",
        "The numbers of the tiles that bodies rest on, in rising order.",
    ),
];

fn describe() -> String {
    let defaults = serde_json::to_value(TileSet::default()).unwrap_or_default();
    let mut file = serde_json::Map::new();
    for (name, meaning) in MEANINGS {
        let mut field = json!({ "is": meaning, "default": defaults[*name] });
        if defaults[*name].is_u64() {
            let least = u32::from(name.starts_with("tile_"));
            field["range"] = json!([least, TILE_SET_MAX_TEXELS]);
        }
        file.insert((*name).to_owned(), field);
    }
    json!({
        "file": file,
        "notes": "Tiles are numbered from 0, row by row from the image's top left. Only whole \
                  tiles count: across there are (width - 2 * margin + spacing) / (tile_width + \
                  spacing) of them, rounded down. An unknown field is refused.",
        "example": {
            "image": "",
            "tile_width": 16,
            "tile_height": 16,
            "margin": 0,
            "spacing": 0,
            "solid": [0, 1, 2]
        }
    })
    .to_string()
}

fn warning(at: &str, message: String) -> AssetProblem {
    AssetProblem {
        level: ProblemLevel::Warning,
        at: at.to_owned(),
        message,
    }
}

/// What of `set` does not fit its image.
fn against_image(file: &AssetFile, set: &TileSet) -> Option<AssetProblem> {
    let image = resolve_asset_path(&file.project, &set.image);
    let size = match image::image_dimensions(image) {
        Ok((width, height)) => [width, height],
        Err(why) => {
            let why = format!("The image \"{}\" can not be read: {why}.", set.image);
            return Some(warning("/image", why));
        }
    };
    let [across, down] = set.grid(size);
    let [width, height] = size;
    let count = u64::from(across) * u64::from(down);
    if count == 0 {
        let why = format!("The image is {width} x {height} pixels: no whole tile fits in it.");
        return Some(warning("", why));
    }
    let outside = set.solid.iter().filter(|tile| u64::from(**tile) >= count);
    let outside: Vec<_> = outside.take(8).map(u32::to_string).collect();
    (!outside.is_empty()).then(|| {
        let why = format!(
            "The image has {across} x {down} tiles, 0 to {}, so these are none: {}.",
            count - 1,
            outside.join(", ")
        );
        warning("/solid", why)
    })
}

fn check(file: &AssetFile, text: &str) -> Result<CheckedAsset, String> {
    let set = TileSet::from_json(text)?;
    let problem = if set.image.is_empty() {
        let level = ProblemLevel::Note;
        let message = "Without an image there is nothing to paint with.".to_owned();
        let at = "/image".to_owned();
        Some(AssetProblem { level, at, message })
    } else {
        against_image(file, &set)
    };
    Ok(CheckedAsset {
        text: set.to_json()?,
        problems: problem.into_iter().collect(),
    })
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use engine_fs::virtual_fs;
    use gpui::{AppContext as _, TestAppContext, VisualTestContext};
    use plugin_editor_api::OpenAssetState;

    use super::*;

    /// A project's folder, gone with the test.
    struct Project(PathBuf);

    impl Project {
        /// With `tiles.png`, 4 tiles across and 2 down.
        fn new(name: &str) -> Self {
            let folder = format!("tile_set_assistant_{name}_{}", std::process::id());
            let root = std::env::temp_dir().join(folder);
            virtual_fs::create_dir_all(&root).unwrap();
            image::RgbaImage::new(64, 32)
                .save(root.join("tiles.png"))
                .unwrap();
            Self(root)
        }

        fn file(&self) -> AssetFile {
            AssetFile {
                project: self.0.clone(),
                path: self.0.join("ground.tileset"),
                relative: "ground.tileset".to_owned(),
            }
        }

        fn check(&self, set: &Value) -> Result<CheckedAsset, String> {
            check(&self.file(), &set.to_string())
        }
    }

    impl Drop for Project {
        fn drop(&mut self) {
            virtual_fs::delete_path(&self.0).ok();
        }
    }

    #[test]
    fn the_example_works_and_every_field_is_described() {
        let project = Project::new("example");
        let layout: Value = serde_json::from_str(&describe()).unwrap();
        let example = project.check(&layout["example"]).unwrap();
        assert!(example.works(), "{:?}", example.problems);
        let defaults = serde_json::to_value(TileSet::default()).unwrap();
        let fields = |value: &Value| -> Vec<String> {
            let mut names: Vec<_> = value.as_object().unwrap().keys().cloned().collect();
            names.sort();
            names
        };
        assert_eq!(fields(&layout["file"]), fields(&defaults));
        assert_eq!(fields(&layout["example"]), fields(&defaults));
    }

    #[test]
    fn a_wrong_file_is_refused_with_the_reason() {
        let project = Project::new("refused");
        for (set, part) in [
            (json!({ "tile_width": 0 }), "tile_width"),
            (json!({ "spacing": 5000 }), "spacing"),
            (json!({ "from_later": 1 }), "from_later"),
        ] {
            let why = project.check(&set).unwrap_err();
            assert!(why.contains(part), "{why}");
        }
    }

    #[test]
    fn what_does_not_fit_the_image_is_told_of() {
        let project = Project::new("image");
        let at = |set: Value| -> Vec<String> {
            let checked = project.check(&set).unwrap();
            assert!(checked.works());
            checked.problems.into_iter().map(|p| p.at).collect()
        };
        assert!(at(json!({ "image": "tiles.png", "solid": [0, 7] })).is_empty());
        assert_eq!(
            at(json!({ "image": "tiles.png", "solid": [8] })),
            ["/solid"]
        );
        assert_eq!(at(json!({ "image": "tiles.png", "tile_width": 65 })), [""]);
        assert_eq!(at(json!({ "image": "none.png" })), ["/image"]);
    }

    #[gpui::test]
    fn an_open_tile_set_is_replaced_as_one_step_and_saved(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        cx.update(|cx| {
            ui::init(cx);
            ui::themes::init(cx);
        });
        let project = Project::new("open");
        let file = project.file();
        let first = TileSet::default().to_json().unwrap();
        virtual_fs::write_file(&file.path, first.as_bytes()).unwrap();
        let mut editor = None;
        let path = file.path.clone();
        let (_, cx) = cx.add_window_view(|window, cx| {
            let view = cx.new(|cx| TileSetEditor::new(path, window, cx));
            editor = Some(view.clone());
            ui::Root::new(view.into(), window, cx)
        });
        let editor = editor.unwrap();

        let tools = format("test").editor.unwrap();
        let look = |cx: &mut VisualTestContext| cx.update(|_, cx| (tools.look)(&file.path, cx));
        let held = |text: &str| {
            Some(OpenAssetState::Ready {
                text: text.to_owned(),
                saved: true,
                save_failed: None,
            })
        };
        assert_eq!(look(cx), held(&first));

        let next = project.check(&json!({ "tile_width": 24, "solid": [3] }));
        let next = next.unwrap().text;
        cx.update(|_, cx| (tools.replace)(&file.path, &next, cx))
            .unwrap();
        cx.run_until_parked();
        assert_eq!(look(cx), held(&next));
        assert_eq!(virtual_fs::read_to_string(&file.path).unwrap(), next);
        let width = |cx: &mut VisualTestContext| {
            editor.read_with(cx, |editor, cx| editor.shown_texts(cx)[1].clone())
        };
        assert_eq!(width(cx), "24", "the panel shows it");

        editor.update_in(cx, |editor, window, cx| editor.undo(window, cx));
        assert_eq!(look(cx), held(&first));
        assert_eq!(width(cx), "16");
    }
}
