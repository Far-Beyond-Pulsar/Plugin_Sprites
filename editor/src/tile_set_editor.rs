//! The tile set editor: the `.tileset` file type and the panel that edits one.
//! The panel names the image, sets the tile grid and marks the solid tiles;
//! each change is saved at once, and a saved tile set reloads in every open
//! scene that uses it.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::*;
use plugin_editor_api::file_types::{CookOutput, CookedFile};
use plugin_editor_api::*;
use plugin_manager::{BuiltinEditorProvider, EditorContext};
use rust_i18n::t;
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

/// The file type's cook: the image is rewritten to where the package holds it
/// (under `assets/`) and returned so the packer ships it.
fn cook(context: &CookContext<'_>) -> Result<CookOutput, String> {
    let shown = context.source_path.display();
    let text = engine_fs::virtual_fs::read_to_string(context.source_path)
        .map_err(|error| format!("could not read '{shown}': {error}"))?;
    let mut set = TileSet::from_json(&text).map_err(|error| format!("'{shown}': {error}"))?;
    let mut images = Vec::new();
    if !set.image.is_empty() {
        let image = project_path(context.project_root, Path::new(&set.image));
        set.image = format!("assets/{}", image.strip_prefix("assets/").unwrap_or(&image));
        images.push(image);
    }
    Ok(CookOutput::new(
        vec![CookedFile {
            path: context.content_path.to_path_buf(),
            bytes: set.to_json()?.into_bytes(),
        }],
        images,
    ))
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
    /// The last save failed: the file is not what is shown.
    unsaved: bool,
    /// The tile set was replaced from outside the panel: the fields show the
    /// one before.
    fields_behind: bool,
    fields: Vec<Entity<InputState>>,
    focus_handle: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

/// How the asset tools read and replace an open tile set.
impl EditsAsset for TileSetEditor {
    fn asset_path(&self) -> Option<&Path> {
        Some(&self.path)
    }

    fn asset_state(&self, _: &App) -> OpenAssetState {
        if self.unreadable {
            return OpenAssetState::Unreadable(self.error.clone().unwrap_or_default());
        }
        match self.set.to_json() {
            Ok(text) => OpenAssetState::Ready {
                text,
                saved: !self.unsaved,
                save_failed: self.error.clone().filter(|_| self.unsaved),
            },
            Err(why) => OpenAssetState::Unreadable(why),
        }
    }

    fn replace_asset(&mut self, text: &str, cx: &mut Context<Self>) -> Result<(), String> {
        if self.unreadable {
            return Err("its editor could not read it".to_owned());
        }
        let next = TileSet::from_json(text)?;
        let new_image = next.image != self.set.image;
        self.change(next, cx);
        if new_image {
            self.read_image_size(cx);
        }
        self.fields_behind = true;
        cx.notify();
        Ok(())
    }
}

impl TileSetEditor {
    pub(crate) fn new(path: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Self {
        track_asset(cx);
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
        let mut subscriptions: Vec<_> = fields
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
        // Replacing has no window at hand, which filling the fields needs.
        subscriptions.push(cx.observe_in(&cx.entity(), window, |this, _, window, cx| {
            if std::mem::take(&mut this.fields_behind) {
                this.show_fields(window, cx);
            }
        }));
        let mut editor = Self {
            path,
            unreadable: error.is_some(),
            unsaved: false,
            fields_behind: false,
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
                    .map_err(|error| error.to_string())
            })
            .err();
        self.unsaved = self.error.is_some();
        cx.notify();
    }

    fn show_fields(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for (at, field) in self.fields.clone().iter().enumerate() {
            let text = field_text(&self.set, at);
            field.update(cx, |input, cx| input.set_value(text, window, cx));
        }
    }

    /// What the fields say, in the order of [`FIELDS`].
    pub(crate) fn shown_texts(&self, cx: &App) -> Vec<String> {
        let fields = self.fields.iter();
        fields
            .map(|field| field.read(cx).value().to_string())
            .collect()
    }

    fn take_fields(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let texts = self.shown_texts(cx);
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

    pub(crate) fn undo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
