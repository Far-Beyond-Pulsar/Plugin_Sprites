//! The tile set editor: the `.tileset` file type and the panel that edits one.
//! The panel names the image, sets the tile grid and marks the solid tiles;
//! each change is saved at once, and a saved tile set reloads in every open
//! scene that uses it.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use ui_common::document_io::Seen;

use gpui::*;
use plugin_editor_api::file_types::{CookOutput, CookedFile};
use plugin_editor_api::*;
use plugin_manager::{BuiltinEditorProvider, EditorContext};
use pulsar_nebula::proto::LaneKind;
use pulsar_nebula::{Builder, JobContext, Resources};
use rust_i18n::t;
use serde::{Deserialize, Serialize};
use sprites_component::{TILE_SET_EXTENSION, TileSet, tile_set_file};
use ui::{
    ActiveTheme, Disableable, Icon, IconName, Sizable, StyledExt as _,
    button::{Button, ButtonVariants as _},
    dock::{Panel, PanelEvent, PanelView},
    h_flex,
    input::{InputEvent, InputState, TextInput},
    v_flex,
};
use ui_common::chrome;

use crate::tile_grid::{TileMark, tile_grid};

/// The provider's id (the registration's).
pub const TILE_SET_PROVIDER_ID: &str = "com.pulsar.tile-set-editor";
const EDITOR_ID: &str = "tile-set-editor";
/// The most states the editor keeps to undo.
const HISTORY: usize = 100;

fn icon() -> IconName {
    IconName::ViewGrid
}

/// A tile set file's text, and what its paths are read against.
#[derive(Serialize, Deserialize)]
struct CookInput {
    project_root: PathBuf,
    content_path: PathBuf,
    text: String,
}

pub const COOK_BUILDER: &str = "sprites.cook_tile_set";

/// The builder, as the plugin's root registers it.
pub const fn cook_builder(origin: &'static str) -> Builder {
    Builder {
        origin,
        id: COOK_BUILDER,
        version: 1,
        lane: LaneKind::Cpu,
        build: cook_build,
    }
}

static COOK: Builder = cook_builder(env!("CARGO_PKG_NAME"));

fn cook_build(_: &JobContext<'_>, _: &Resources, input: &[u8]) -> Result<Vec<u8>, String> {
    let input: CookInput = pulsar_nebula::decode(input)?;
    pulsar_nebula::encode(&transform(input)?)
}

/// The image is rewritten to where the package holds it (under `assets/`) and
/// returned so the packer ships it.
fn transform(input: CookInput) -> Result<CookOutput, String> {
    let mut set = TileSet::from_json(&input.text)?;
    let mut images = Vec::new();
    if !set.image.is_empty() {
        let image = project_path(&input.project_root, Path::new(&set.image));
        set.image = format!("assets/{}", image.strip_prefix("assets/").unwrap_or(&image));
        images.push(image);
    }
    Ok(CookOutput::new(
        vec![CookedFile {
            path: input.content_path,
            bytes: set.to_json()?.into_bytes(),
        }],
        images,
    ))
}

/// The file type's cook: a Nebula job, here or on the cluster.
fn cook(context: &CookContext<'_>) -> Result<CookOutput, String> {
    let shown = context.source_path.display();
    let text = engine_fs::virtual_fs::read_to_string(context.source_path)
        .map_err(|error| format!("could not read '{shown}': {error}"))?;
    let input = CookInput {
        project_root: context.project_root.to_path_buf(),
        content_path: context.content_path.to_path_buf(),
        text,
    };
    let title = format!("Cook {}", context.content_path.display());
    pulsar_nebula::call(&COOK, title, &input).map_err(|error| format!("'{shown}': {error}"))
}

/// `path` as a project path, with `/`.
fn project_path(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

/// Opens `.tileset` files in the tile set editor.
pub struct TileSetEditorProvider;

impl TileSetEditorProvider {
    /// The registration's factory.
    pub fn create() -> Arc<dyn BuiltinEditorProvider> {
        Arc::new(Self)
    }
}

impl BuiltinEditorProvider for TileSetEditorProvider {
    fn provider_id(&self) -> &str {
        TILE_SET_PROVIDER_ID
    }

    fn file_types(&self) -> Vec<FileTypeDefinition> {
        vec![FileTypeDefinition {
            id: FileTypeId::new(TILE_SET_EXTENSION),
            extension: TILE_SET_EXTENSION.to_owned(),
            display_name: t!("Sprites.TileSet.TypeName").to_string(),
            icon: icon(),
            color: gpui::rgb(0xA78BFA).into(),
            structure: FileStructure::Standalone,
            default_content: serde_json::to_value(TileSet::default()).unwrap_or_default(),
            creation_directory: None,
            cook,
            categories: vec!["2D".to_owned()],
        }]
    }

    fn editors(&self) -> Vec<EditorMetadata> {
        vec![EditorMetadata {
            id: EditorId::new(EDITOR_ID),
            display_name: t!("Sprites.TileSet.Editor").to_string(),
            supported_file_types: vec![FileTypeId::new(TILE_SET_EXTENSION)],
        }]
    }

    fn can_handle(&self, editor_id: &EditorId) -> bool {
        editor_id.as_str() == EDITOR_ID
    }

    fn create_editor(
        &self,
        file_path: PathBuf,
        _editor_context: &EditorContext,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Arc<dyn PanelView>, PluginError> {
        let panel = cx.new(|cx| TileSetEditor::new(file_path, window, cx));
        Ok(Arc::new(panel))
    }
}

/// The text fields, in order: the image, then the grid's numbers.
const FIELDS: [&str; 5] = [
    "Sprites.TileSet.Image",
    "Sprites.TileSet.TileWidth",
    "Sprites.TileSet.TileHeight",
    "Sprites.TileSet.Margin",
    "Sprites.TileSet.Spacing",
];

fn field_text(set: &TileSet, field: usize) -> String {
    match field {
        0 => set.image.clone(),
        1 => set.tile_width.to_string(),
        2 => set.tile_height.to_string(),
        3 => set.margin.to_string(),
        _ => set.spacing.to_string(),
    }
}

pub struct TileSetEditor {
    path: PathBuf,
    set: TileSet,
    /// The image's size, when it could be read.
    image_size: Option<[u32; 2]>,
    /// The states before each change, oldest first.
    history: Vec<TileSet>,
    /// Why the file could not be read (it is then never written over), or
    /// could not be saved.
    error: Option<String>,
    unreadable: bool,
    fields: Vec<Entity<InputState>>,
    focus_handle: FocusHandle,
    _subscriptions: Vec<Subscription>,
    /// The last write failed: the file lacks what is shown.
    unwritten: bool,
    /// What the file held when it was last read or written here.
    seen: Seen,
    me: WeakEntity<Self>,
}

impl TileSetEditor {
    fn new(path: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let seen = Seen::default();
        seen.note_file(&path);
        let read = engine_fs::virtual_fs::read_to_string(&path)
            .map_err(|error| error.to_string())
            .and_then(|text| TileSet::from_json(&text));
        let (set, error) = match read {
            Ok(set) => (set, None),
            Err(error) => (TileSet::default(), Some(error)),
        };
        let fields: Vec<_> = (0..FIELDS.len())
            .map(|_| cx.new(|cx| InputState::new(window, cx)))
            .collect();
        for (at, field) in fields.iter().enumerate() {
            let text = field_text(&set, at);
            field.update(cx, |input, cx| input.set_value(text, window, cx));
        }
        let subscriptions = fields
            .iter()
            .map(|field| {
                cx.subscribe_in(
                    field,
                    window,
                    |this: &mut Self, _, event: &InputEvent, window, cx| {
                        if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                            this.take_fields(window, cx);
                        }
                    },
                )
            })
            .collect();
        let mut editor = Self {
            unwritten: false,
            seen,
            me: cx.weak_entity(),
            path,
            unreadable: error.is_some(),
            error,
            set,
            image_size: None,
            history: Vec::new(),
            fields,
            focus_handle: cx.focus_handle(),
            _subscriptions: subscriptions,
        };
        editor.read_image_size(cx);
        editor
    }

    /// Reads the image's size off the UI thread.
    fn read_image_size(&mut self, cx: &mut Context<Self>) {
        self.image_size = None;
        if self.set.image.is_empty() {
            return;
        }
        let image = self.set.image.clone();
        let file = tile_set_file(&image);
        let read = cx.background_executor().spawn(async move {
            image::image_dimensions(file)
                .ok()
                .map(|(width, height)| [width, height])
        });
        cx.spawn(async move |this, cx| {
            let size = read.await;
            let _ = this.update(cx, |this, cx| {
                // The field may name another image by now.
                if this.set.image == image {
                    this.image_size = size;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Writes `next` to the file, as one change.
    fn change(&mut self, next: TileSet, cx: &mut Context<Self>) {
        if self.unreadable || next == self.set {
            return;
        }
        if let Err(error) = next.check() {
            self.error = Some(error);
            cx.notify();
            return;
        }
        self.history.push(std::mem::replace(&mut self.set, next));
        if self.history.len() > HISTORY {
            self.history.remove(0);
        }
        self.save(cx);
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        self.error = self
            .set
            .to_json()
            .and_then(|text| {
                engine_fs::virtual_fs::save_file(&self.path, text.as_bytes())
                    .map_err(|error| error.to_string())?;
                self.seen.note(text.as_bytes());
                Ok(())
            })
            .err();
        self.unwritten = self.error.is_some();
        cx.notify();
    }

    fn show_fields(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for (at, field) in self.fields.clone().iter().enumerate() {
            let text = field_text(&self.set, at);
            field.update(cx, |input, cx| input.set_value(text, window, cx));
        }
    }

    fn take_fields(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let texts: Vec<String> = self
            .fields
            .iter()
            .map(|field| field.read(cx).value().to_string())
            .collect();
        let number = |at: usize, held: u32| texts[at].trim().parse().unwrap_or(held);
        let image = self.project_image(texts[0].trim());
        let next = TileSet {
            image,
            tile_width: number(1, self.set.tile_width),
            tile_height: number(2, self.set.tile_height),
            margin: number(3, self.set.margin),
            spacing: number(4, self.set.spacing),
            solid: self.set.solid.clone(),
        };
        let new_image = next.image != self.set.image;
        self.change(next, cx);
        if new_image {
            self.read_image_size(cx);
        }
        self.show_fields(window, cx);
    }

    /// `text` as the file names its image: a project path.
    fn project_image(&self, text: &str) -> String {
        match engine_state::get_project_path() {
            Some(root) => project_path(Path::new(&root), Path::new(text)),
            None => text.replace('\\', "/"),
        }
    }

    fn undo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(last) = self.history.pop() else {
            return;
        };
        let new_image = last.image != self.set.image;
        self.set = last;
        self.save(cx);
        if new_image {
            self.read_image_size(cx);
        }
        self.show_fields(window, cx);
    }

    fn name_text(&self) -> String {
        self.path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default()
    }
}

impl EventEmitter<PanelEvent> for TileSetEditor {}

impl Focusable for TileSetEditor {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Panel for TileSetEditor {
    fn panel_name(&self) -> &'static str {
        "tile_set_editor"
    }

    fn tab_name(&self, _: &App) -> Option<SharedString> {
        Some(self.name_text().into())
    }

    fn tab_icon(&self, _: &App) -> Option<IconName> {
        Some(icon())
    }

    fn panel_file_path(&self, _: &App) -> Option<PathBuf> {
        Some(self.path.clone())
    }

    fn tab_unsaved(&self, _: &App) -> bool {
        self.unwritten
    }

    fn can_save_tab(&self, _: &App) -> bool {
        !self.unreadable
    }

    fn save_tab(&mut self, _: &mut Window, cx: &mut App) -> ui::dock::SaveTab {
        ui_common::document_io::save_later(self.me.clone(), cx, |editor, cx| {
            let written = editor
                .set
                .to_json()
                .and_then(|text| editor.seen.check(&editor.path, text.as_bytes()))
                .and_then(|()| {
                    editor.save(cx);
                    editor.error.clone().map_or(Ok(()), Err)
                });
            Task::ready(written)
        })
    }

    fn title(&self, _: &Window, _: &App) -> AnyElement {
        self.name_text().into_any_element()
    }
}

impl Render for TileSetEditor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        let mut fields = v_flex().w(px(320.)).gap_1().flex_shrink_0();
        for (key, field) in FIELDS.iter().zip(&self.fields) {
            fields = fields.child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(div().w(px(110.)).text_sm().child(t!(*key).to_string()))
                    .child(div().flex_1().child(TextInput::new(field).small())),
            );
        }
        fields = fields.child(
            div()
                .text_sm()
                .text_color(muted)
                .child(t!("Sprites.TileSet.SolidHint").to_string()),
        );
        let toolbar = chrome::toolbar(cx)
            .child(div().text_base().font_semibold().child(self.name_text()))
            .child(chrome::divider(cx))
            .child(
                Button::new("tile-set-undo")
                    .label(t!("Sprites.TileSet.Undo").to_string())
                    .small()
                    .ghost()
                    .disabled(self.history.is_empty())
                    .on_click(cx.listener(|this, _, window, cx| this.undo(window, cx))),
            );

        let grid = self.image_size.map(|size| {
            let set = self.set.clone();
            tile_grid(
                tile_set_file(&set.image),
                size,
                &set,
                |tile| TileMark {
                    chosen: false,
                    solid: set.solid.contains(&tile),
                },
                |this: &mut Self, tile, cx| {
                    let mut next = this.set.clone();
                    if !next.solid.remove(&tile) {
                        next.solid.insert(tile);
                    }
                    this.change(next, cx);
                },
                cx,
            )
        });

        let error = self.error.clone().map(|error| {
            let danger = cx.theme().danger;
            chrome::banner(danger)
                .child(Icon::new(IconName::CircleX).text_color(danger))
                .child(div().text_sm().child(error))
        });

        v_flex()
            .size_full()
            .track_focus(&self.focus_handle)
            .bg(cx.theme().background)
            .child(toolbar)
            .children(error)
            .child(
                v_flex()
                    .id("tile-set-editor")
                    .flex_1()
                    .overflow_scroll()
                    .p_3()
                    .child(h_flex().gap_4().items_start().child(fields).children(grid)),
            )
    }
}

#[cfg(test)]
mod tests {
    // Not `super::*`: gpui's has a `test` of its own.
    use std::path::Path;

    use plugin_editor_api::CookContext;

    use super::{TileSet, cook};

    #[test]
    fn a_packaged_tile_set_names_the_image_the_package_ships() {
        let project = tempfile::tempdir().unwrap();
        let source = project.path().join("ground.tileset");
        let set = TileSet {
            image: "art/ground.png".into(),
            ..Default::default()
        };
        engine_fs::virtual_fs::write_file(&source, set.to_json().unwrap().as_bytes()).unwrap();

        let cooked = cook(&CookContext {
            project_root: project.path(),
            source_path: &source,
            content_path: Path::new("assets/ground.tileset"),
            optimization: Default::default(),
        })
        .unwrap();

        assert_eq!(cooked.dependencies, ["art/ground.png"]);
        let text = String::from_utf8(cooked.files[0].bytes.clone()).unwrap();
        assert_eq!(
            TileSet::from_json(&text).unwrap().image,
            "assets/art/ground.png"
        );
    }
}
