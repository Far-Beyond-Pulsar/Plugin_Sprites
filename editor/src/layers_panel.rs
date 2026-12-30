//! The layers panel of a 2D level: its sorting layers, front first, each with
//! show/hide, lock, move up and down, and "move the selection here"; a new
//! layer takes the selection in front of the others. The project's named layers
//! show their names and are listed even when empty; their order is the
//! project's, so they do not move up or down here. Every button is one undo
//! step (see [`crate::layers`]).

use std::sync::Arc;

use gpui::*;
use rust_i18n::t;
use sprites_component::project_sorting_layers;
use ui::{
    ActiveTheme, Disableable, IconName, Sizable,
    button::{Button, ButtonVariants as _},
    h_flex, v_flex,
};
use ui_level_editor::{LevelEditorState, ModePanelContext};

use crate::layers::{self, Layer, LayerEdit, LayerOp};

type SharedState = Arc<parking_lot::RwLock<LevelEditorState>>;
/// What the panel shows, as far as it can change.
type Signature = (u64, u64, Vec<String>);

pub struct LayersPanel {
    state: SharedState,
    focus_handle: FocusHandle,
    pump_started: bool,
    last_signature: Signature,
}

/// The 2D level kind's left dock: the layers panel.
pub fn build_panels(ctx: &mut ModePanelContext<'_, '_>) -> Vec<Arc<dyn ui::dock::PanelView>> {
    let state = ctx.state.clone();
    let panel = ctx.cx.new(|cx| LayersPanel::new(state, cx));
    vec![Arc::new(panel)]
}

impl LayersPanel {
    fn new(state: SharedState, cx: &mut Context<Self>) -> Self {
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
        (
            state.scene.world_revision(),
            state.scene.rebuild_epoch,
            state.scene.selected_objects(),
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

    fn button(
        &self,
        id: String,
        icon: IconName,
        tooltip: String,
        disabled: bool,
        op: LayerOp,
        cx: &mut Context<Self>,
    ) -> Button {
        let state = self.state.clone();
        Button::new(SharedString::from(id))
            .icon(icon)
            .xsmall()
            .ghost()
            .tooltip(tooltip)
            .disabled(disabled)
            .on_click(cx.listener(move |_, _, _, cx| {
                LayerEdit::run(&mut state.write(), op.clone());
                cx.notify();
            }))
    }

    /// `above` and `below` are the neighbouring layers' numbers, when the
    /// layer may change places with them.
    fn row(
        &self,
        layer: Layer,
        name: Option<&str>,
        above: Option<i32>,
        below: Option<i32>,
        selected: &[String],
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let number = layer.number;
        let id = |action: &str| format!("layer-{action}-{number}");
        let eye = if layer.visible {
            IconName::Eye
        } else {
            IconName::EyeOff
        };
        let lock = if layer.locked {
            IconName::Lock
        } else {
            IconName::LockSlash
        };
        h_flex()
            .w_full()
            .gap_1()
            .items_center()
            .child(self.button(
                id("visible"),
                eye,
                t!("Sprites.Layers.ToggleVisible").to_string(),
                layer.sprites == 0,
                LayerOp::SetVisible(number, !layer.visible),
                cx,
            ))
            .child(self.button(
                id("lock"),
                lock,
                t!("Sprites.Layers.ToggleLocked").to_string(),
                layer.sprites == 0,
                LayerOp::SetLocked(number, !layer.locked),
                cx,
            ))
            .child(
                div().flex_1().text_sm().child(match name {
                    Some(name) => t!(
                        "Sprites.Layers.NamedRow",
                        name = name,
                        count = layer.sprites
                    )
                    .to_string(),
                    None => {
                        t!("Sprites.Layers.Row", number = number, count = layer.sprites).to_string()
                    }
                }),
            )
            .child(self.button(
                id("up"),
                IconName::ArrowUp,
                t!("Sprites.Layers.Forward").to_string(),
                above.is_none(),
                LayerOp::Swap(number, above.unwrap_or(number)),
                cx,
            ))
            .child(self.button(
                id("down"),
                IconName::ArrowDown,
                t!("Sprites.Layers.Back").to_string(),
                below.is_none(),
                LayerOp::Swap(number, below.unwrap_or(number)),
                cx,
            ))
            .child(self.button(
                id("assign"),
                IconName::Plus,
                t!("Sprites.Layers.Assign").to_string(),
                selected.is_empty(),
                LayerOp::Assign(selected.to_vec(), number),
                cx,
            ))
    }
}

impl EventEmitter<ui::dock::PanelEvent> for LayersPanel {}

impl Focusable for LayersPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for LayersPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.start_pump(window, cx);
        let (sprites, selected) = {
            let state = self.state.read();
            (
                layers::sprites(&state.scene.world()),
                state.scene.selected_objects(),
            )
        };
        let named = project_sorting_layers();
        let name_of = |number: i32| {
            named
                .iter()
                .find(|layer| layer.number == number)
                .map(|layer| layer.name.as_str())
        };
        let rows = layers::layers_with_named(&sprites, &named);
        let front = layers::new_layer_number(&sprites);
        let mut list = v_flex().w_full().gap_1();
        for (index, layer) in rows.iter().enumerate() {
            // Two unnamed layers may swap numbers; a name stays with its
            // number, so swapping with a named layer would rename sprites.
            let movable = |other: i32| {
                (name_of(layer.number).is_none() && name_of(other).is_none()).then_some(other)
            };
            let above = index.checked_sub(1).and_then(|i| movable(rows[i].number));
            let below = rows.get(index + 1).and_then(|next| movable(next.number));
            let name = name_of(layer.number);
            list = list.child(self.row(*layer, name, above, below, &selected, cx));
        }
        let state = self.state.clone();
        let assign = selected.clone();
        v_flex()
            .size_full()
            .gap_2()
            .p_2()
            .bg(cx.theme().background)
            .child(
                Button::new("layer-new")
                    .label(t!("Sprites.Layers.NewFromSelection").to_string())
                    .small()
                    .disabled(selected.is_empty())
                    .on_click(cx.listener(move |_, _, _, cx| {
                        LayerEdit::run(&mut state.write(), LayerOp::Assign(assign.clone(), front));
                        cx.notify();
                    })),
            )
            .child(if rows.is_empty() {
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(t!("Sprites.Layers.Empty").to_string())
                    .into_any_element()
            } else {
                list.into_any_element()
            })
    }
}

impl ui::dock::Panel for LayersPanel {
    fn panel_name(&self) -> &'static str {
        "sprites.layers"
    }

    fn title(&self, _: &Window, _: &App) -> AnyElement {
        t!("Sprites.Layers.Title").to_string().into_any_element()
    }
}
