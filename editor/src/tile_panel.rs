//! The Tile Paint mode's panel: the tools, the flips and the selected
//! tilemap's tiles to paint with.

use std::sync::Arc;

use gpui::*;
use rust_i18n::t;
use sprites_component::{Tilemap2DComponent, tile_set_file};
use ui::{
    ActiveTheme, IconName, Selectable, Sizable,
    button::{Button, ButtonVariants as _},
    h_flex, v_flex,
};
use ui_common::chrome;
use ui_level_editor::LevelEditorState;

use crate::level2d::draws_2d_world;
use crate::tile_grid::{TileMark, tile_grid};
use crate::tile_paint::{PaintTool, TilePaint, selected_tilemap};

type SharedState = Arc<parking_lot::RwLock<LevelEditorState>>;

/// What the panel shows, as far as it can change.
type Signature = (
    u64,
    u64,
    Vec<String>,
    (PaintTool, u32, bool, bool),
    u64,
    bool,
);

pub struct TilePalettePanel {
    state: SharedState,
    focus_handle: FocusHandle,
    pump_started: bool,
    last_signature: Signature,
}

impl TilePalettePanel {
    pub fn new(state: SharedState, cx: &mut Context<Self>) -> Self {
        let last_signature = Self::signature(&state);
        Self {
            state,
            focus_handle: cx.focus_handle(),
            pump_started: false,
            last_signature,
        }
    }

    fn signature(state: &SharedState) -> Signature {
        let state = state.read();
        let brush = state.editor.plugins.get_or_default::<TilePaint>();
        // The tile set arrives a while after it is named.
        let version = selected_tilemap(&state).map_or(0, |(_, _, instance)| {
            state
                .scene
                .world()
                .get::<Tilemap2DComponent>(instance)
                .map_or(0, |tilemap| tilemap.loaded.version() + 1)
        });
        (
            state.scene.world_revision(),
            state.scene.rebuild_epoch,
            state.scene.selected_objects(),
            (brush.tool, brush.tile, brush.flip_x, brush.flip_y),
            version,
            draws_2d_world(&state),
        )
    }

    fn start_pump(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.pump_started {
            return;
        }
        self.pump_started = true;
        ui_level_editor::extend::spawn_frame_pump(&cx.entity(), window, |this, _, cx| {
            let signature = Self::signature(&this.state);
            if signature != this.last_signature {
                this.last_signature = signature;
                cx.notify();
            }
        });
    }

    fn brush_button(
        &self,
        id: &'static str,
        label: String,
        on: bool,
        set: impl Fn(&mut TilePaint) + 'static,
        cx: &mut Context<Self>,
    ) -> Button {
        let state = self.state.clone();
        Button::new(id)
            .label(label)
            .xsmall()
            .ghost()
            .selected(on)
            .on_click(cx.listener(move |_, _, _, cx| {
                set(state.write().editor.plugins.get_mut::<TilePaint>());
                cx.notify();
            }))
    }

    fn empty(title: String, next: String, cx: &mut Context<Self>) -> AnyElement {
        chrome::empty_state(IconName::ViewGrid, title, next, cx).into_any_element()
    }

    /// The selected tilemap's tiles, or why there are none to show.
    fn palette(&self, chosen: u32, cx: &mut Context<Self>) -> AnyElement {
        let held = {
            let state = self.state.read();
            selected_tilemap(&state).and_then(|(_, _, instance)| {
                let world = state.scene.world();
                let tilemap = world.get::<Tilemap2DComponent>(instance)?;
                let shown = tilemap.loaded.for_path(&tilemap.tile_set).map(|loaded| {
                    (
                        loaded.set.clone(),
                        loaded.image.as_ref().map(|image| image.size),
                    )
                });
                Some((tilemap.tile_set.to_string(), shown))
            })
        };
        let Some((path, shown)) = held else {
            return Self::empty(
                t!("Sprites.TilePaint.NoTilemapTitle").to_string(),
                t!("Sprites.TilePaint.NoTilemap").to_string(),
                cx,
            );
        };
        if path.is_empty() {
            return Self::empty(
                t!("Sprites.TilePaint.NoTileSetTitle").to_string(),
                t!("Sprites.TilePaint.NoTileSet").to_string(),
                cx,
            );
        }
        let Some((set, Some(size))) = shown else {
            let loading = t!("Sprites.TilePaint.Loading", path = path).to_string();
            return Self::empty(loading, String::new(), cx);
        };
        let state = self.state.clone();
        let solid = set.solid.clone();
        tile_grid(
            tile_set_file(&set.image),
            size,
            &set,
            move |tile| TileMark {
                chosen: tile == chosen,
                solid: solid.contains(&tile),
            },
            move |_: &mut Self, tile, _| {
                let mut state = state.write();
                let brush = state.editor.plugins.get_mut::<TilePaint>();
                brush.tile = tile;
                if matches!(brush.tool, PaintTool::Erase | PaintTool::Pick) {
                    brush.tool = PaintTool::Brush;
                }
            },
            cx,
        )
        .into_any_element()
    }
}

impl EventEmitter<ui::dock::PanelEvent> for TilePalettePanel {}

impl Focusable for TilePalettePanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for TilePalettePanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.start_pump(window, cx);
        let brush = self
            .state
            .read()
            .editor
            .plugins
            .get_or_default::<TilePaint>();
        let mut tools = h_flex().w_full().flex_wrap().gap_1();
        for tool in PaintTool::ALL {
            tools = tools.child(self.brush_button(
                tool.key(),
                tool.name(),
                brush.tool == tool,
                move |brush| brush.tool = tool,
                cx,
            ));
        }
        let flips = h_flex()
            .gap_1()
            .child(self.brush_button(
                "flip-x",
                t!("Sprites.TilePaint.FlipX").to_string(),
                brush.flip_x,
                |brush| brush.flip_x = !brush.flip_x,
                cx,
            ))
            .child(self.brush_button(
                "flip-y",
                t!("Sprites.TilePaint.FlipY").to_string(),
                brush.flip_y,
                |brush| brush.flip_y = !brush.flip_y,
                cx,
            ));
        let not_drawn = (!draws_2d_world(&self.state.read())).then(|| {
            chrome::message(
                chrome::Severity::Warning,
                t!("Sprites.TilePaint.NotDrawn").to_string(),
                cx,
            )
        });
        v_flex()
            .size_full()
            .bg(cx.theme().background)
            .child(chrome::stacked_header(cx).child(tools).child(flips))
            .children(not_drawn)
            .child(
                v_flex()
                    .id("tile-palette")
                    .flex_1()
                    .overflow_scroll()
                    .p_3()
                    .child(self.palette(brush.tile, cx)),
            )
    }
}

impl ui::dock::Panel for TilePalettePanel {
    fn panel_name(&self) -> &'static str {
        "sprites.tile_palette"
    }

    fn title(&self, _: &Window, _: &App) -> AnyElement {
        t!("Sprites.TilePaint.Palette")
            .to_string()
            .into_any_element()
    }
}
