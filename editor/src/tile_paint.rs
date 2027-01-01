//! The "Tile Paint" tool mode: paints the selected object's
//! `Tilemap2DComponent` in the front view. A brush and an eraser draw as they
//! are dragged, a rectangle and a flood fill act on a whole area, and the
//! picker takes the tile under the pointer. A stroke shows as it goes and is
//! one undo step on release.

use std::sync::Arc;

use gpui::{AppContext as _, Keystroke};
use pulsar_scene_model::Transform;
use pulsar_scene_model::attachments;
use pulsar_scenedb::{Entity, World};
use rust_i18n::t;
use sprites_component::{CellWrite, FLIP_X, FLIP_Y, Tilemap2DComponent, cell_of, line, tile_of};
use ui_level_editor::commands::{CommandResult, SceneCommand, execute_command};
use ui_level_editor::extend::ExtensionCommand;
use ui_level_editor::scene_edit::objects;
use ui_level_editor::tool_modes::{EditorCommand, ToolWidget, ToolWidgetEdit};
use ui_level_editor::{
    LevelEditorState, ModePanelContext, OverlayDepth, OverlayLine, PointerKind, StatusReadout,
    ToolMode, ToolModeContext, ToolModeId, ToolOverlay, ToolPointerEvent, ToolPointerResult,
};

use engine_backend::scene::SceneWorldExt;

use crate::level2d::draws_2d_world;

pub const TILE_PAINT_MODE: ToolModeId = ToolModeId("sprites.tile_paint");

const CURSOR_COLOR: [f32; 4] = [1.0, 1.0, 1.0, 0.9];
const ERASE_COLOR: [f32; 4] = [0.95, 0.35, 0.35, 0.9];
const GRID_COLOR: [f32; 4] = [0.65, 0.55, 0.98, 0.6];

/// What a press does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PaintTool {
    #[default]
    Brush,
    Erase,
    Rectangle,
    Fill,
    Pick,
}

impl PaintTool {
    pub const ALL: [Self; 5] = [
        Self::Brush,
        Self::Erase,
        Self::Rectangle,
        Self::Fill,
        Self::Pick,
    ];

    /// The unmodified key that chooses the tool.
    pub fn key(self) -> &'static str {
        match self {
            Self::Brush => "b",
            Self::Erase => "e",
            Self::Rectangle => "r",
            Self::Fill => "g",
            Self::Pick => "i",
        }
    }

    pub fn name(self) -> String {
        match self {
            Self::Brush => t!("Sprites.TilePaint.Brush"),
            Self::Erase => t!("Sprites.TilePaint.Erase"),
            Self::Rectangle => t!("Sprites.TilePaint.Rectangle"),
            Self::Fill => t!("Sprites.TilePaint.Fill"),
            Self::Pick => t!("Sprites.TilePaint.Pick"),
        }
        .to_string()
    }
}

/// The tilemap component a stroke writes.
#[derive(Clone, Debug, PartialEq)]
struct Target {
    object_id: String,
    /// The component's index in its object's list.
    index: usize,
}

/// A stroke under way.
#[derive(Clone)]
struct Stroke {
    target: Target,
    start: (i32, i32),
    last: (i32, i32),
    /// The writes that put back what the stroke changed, newest first.
    before: Vec<CellWrite>,
}

/// The mode's state: the brush, shared with the palette panel.
#[derive(Clone, Default)]
pub struct TilePaint {
    pub tool: PaintTool,
    pub tile: u32,
    pub flip_x: bool,
    pub flip_y: bool,
    hover: Option<(i32, i32)>,
    stroke: Option<Stroke>,
}

ui_level_editor::plugin_state!(TilePaint);

impl TilePaint {
    /// The cell the tool writes.
    fn cell(&self) -> u16 {
        match self.tool {
            PaintTool::Erase => 0,
            _ => cell_of(self.tile, self.flip_x, self.flip_y),
        }
    }
}

/// The first tilemap of the selected object, its component index and entity.
pub fn selected_tilemap(state: &LevelEditorState) -> Option<(String, usize, Entity)> {
    let object_id = state.scene.selected_object()?;
    let world = state.scene.world();
    let owner = world.entity_for(&object_id)?;
    let (index, instance) = attachments::instances(&world, owner)
        .into_iter()
        .enumerate()
        .find(|&(_, instance)| world.get::<Tilemap2DComponent>(instance).is_some())?;
    Some((object_id.to_string(), index, instance))
}

/// Where the owner of a tilemap puts its cells.
#[derive(Clone, Copy)]
struct Pose {
    position: [f64; 3],
    /// Radians.
    roll: f64,
    scale: [f64; 2],
}

impl Pose {
    fn of(world: &World, object_id: &str) -> Option<Self> {
        let owner = world.entity_for(object_id)?;
        let t = world.get::<Transform>(owner)?.load();
        Some(Self {
            position: t.position,
            roll: f64::from(t.rotation[2]).to_radians(),
            scale: [f64::from(t.scale[0]).abs(), f64::from(t.scale[1]).abs()],
        })
    }

    fn to_world(self, local: [f32; 2]) -> [f64; 3] {
        let (x, y) = (
            f64::from(local[0]) * self.scale[0],
            f64::from(local[1]) * self.scale[1],
        );
        let (sin, cos) = self.roll.sin_cos();
        [
            self.position[0] + x * cos - y * sin,
            self.position[1] + x * sin + y * cos,
            self.position[2],
        ]
    }

    fn to_local(self, world: [f64; 2]) -> Option<[f32; 2]> {
        if self.scale[0] == 0.0 || self.scale[1] == 0.0 {
            return None;
        }
        let (x, y) = (world[0] - self.position[0], world[1] - self.position[1]);
        let (sin, cos) = self.roll.sin_cos();
        Some([
            ((x * cos + y * sin) / self.scale[0]) as f32,
            ((-x * sin + y * cos) / self.scale[1]) as f32,
        ])
    }
}

/// The world point under the pointer in a view looking straight at the 2D
/// plane; `None` in any other view.
fn pointer_world(event: &ToolPointerEvent, ctx: &ToolModeContext) -> Option<[f64; 2]> {
    let half_height = f64::from(ctx.state.editor.view_ortho_half_height?);
    if ctx.camera.yaw.abs() > 1e-3 || ctx.camera.pitch.abs() > 1e-3 {
        return None;
    }
    let (width, height) = (
        f64::from(ctx.viewport.width),
        f64::from(ctx.viewport.height),
    );
    if !(width > 0.0 && height > 0.0) {
        return None;
    }
    let half_width = half_height * width / height;
    Some([
        ctx.camera.position[0] + (f64::from(event.norm_x) * 2.0 - 1.0) * half_width,
        ctx.camera.position[1] + (1.0 - f64::from(event.norm_y) * 2.0) * half_height,
    ])
}

/// The cell of `instance`'s map under the pointer.
fn pointer_cell(
    event: &ToolPointerEvent,
    ctx: &ToolModeContext,
    object_id: &str,
    instance: Entity,
) -> Option<(i32, i32)> {
    let at = pointer_world(event, ctx)?;
    let world = ctx.state.scene.world();
    let local = Pose::of(&world, object_id)?.to_local(at)?;
    world
        .get::<Tilemap2DComponent>(instance)?
        .cell_at(local[0], local[1])
}

fn instance_of(world: &World, target: &Target) -> Option<Entity> {
    let owner = world.entity_for(&target.object_id)?;
    attachments::instances(world, owner)
        .get(target.index)
        .copied()
}

/// Write `writes`, without an undo step, returning what puts them back.
fn write(state: &mut LevelEditorState, target: &Target, writes: &[CellWrite]) -> Vec<CellWrite> {
    let before = {
        let mut world = state.scene.world_mut();
        let Some(instance) = instance_of(&world, target) else {
            return Vec::new();
        };
        // Taking the component mutably marks it changed: only for a real one.
        let changes = world
            .get::<Tilemap2DComponent>(instance)
            .is_some_and(|tilemap| writes.iter().any(|w| tilemap.map.get(w.x, w.y) != w.cell));
        if !changes {
            return Vec::new();
        }
        match world.get_mut::<Tilemap2DComponent>(instance) {
            Some(mut tilemap) => tilemap.map.apply(writes),
            None => return Vec::new(),
        }
    };
    if !before.is_empty() {
        state.scene.bump_revision(true);
    }
    before
}

/// A finished stroke as one undo step.
struct PaintCells {
    target: Target,
    writes: Vec<CellWrite>,
}

impl ExtensionCommand for PaintCells {
    fn label(&self) -> String {
        t!("Sprites.TilePaint.Edit").to_string()
    }

    fn scope(&self, _world: &World) -> Vec<String> {
        vec![self.target.object_id.clone()]
    }

    fn apply(self: Box<Self>, state: &mut LevelEditorState) -> CommandResult {
        if write(state, &self.target, &self.writes).is_empty() {
            CommandResult::noop("The tiles already are like that")
        } else {
            CommandResult::ok(vec![self.target.object_id])
        }
    }

    fn describe(&self) -> String {
        format!("PaintCells({:?}, {} cells)", self.target, self.writes.len())
    }
}

/// Keep what a stroke showed: put back what it found, then write the result as
/// a command, so undo returns to it.
fn commit(state: &mut LevelEditorState, stroke: Stroke) {
    let after: Vec<CellWrite> = {
        let world = state.scene.world();
        let Some(tilemap) = instance_of(&world, &stroke.target)
            .and_then(|instance| world.get::<Tilemap2DComponent>(instance))
        else {
            return;
        };
        stroke
            .before
            .iter()
            .map(|w| CellWrite {
                cell: tilemap.map.get(w.x, w.y),
                ..*w
            })
            .collect()
    };
    if after.is_empty() {
        return;
    }
    write(state, &stroke.target, &stroke.before);
    execute_command(
        state,
        SceneCommand::Extension(Box::new(PaintCells {
            target: stroke.target,
            writes: after,
        })),
    );
}

fn paint(state: &mut LevelEditorState) -> &mut TilePaint {
    state.editor.plugins.get_mut::<TilePaint>()
}

fn finish(state: &mut LevelEditorState) {
    let Some(mut stroke) = paint(state).stroke.take() else {
        return;
    };
    let tool = paint(state).tool;
    if tool == PaintTool::Rectangle {
        let cell = paint(state).cell();
        let writes = {
            let world = state.scene.world();
            let Some(tilemap) = instance_of(&world, &stroke.target)
                .and_then(|instance| world.get::<Tilemap2DComponent>(instance))
            else {
                return;
            };
            tilemap.map.rect_writes(stroke.start, stroke.last, cell)
        };
        stroke.before = write(state, &stroke.target, &writes);
    }
    commit(state, stroke);
}

fn cancel(state: &mut LevelEditorState) -> bool {
    let Some(stroke) = paint(state).stroke.take() else {
        return false;
    };
    write(state, &stroke.target, &stroke.before);
    true
}

fn press(event: &ToolPointerEvent, ctx: &mut ToolModeContext) -> ToolPointerResult {
    // A release that never came.
    finish(ctx.state);
    let mods = event.holding_mods;
    if ctx.state.play.pie.active || mods.alt || mods.shift || mods.secondary() {
        return ToolPointerResult::PassThrough;
    }
    let Some((object_id, index, instance)) = selected_tilemap(ctx.state) else {
        return ToolPointerResult::PassThrough;
    };
    if objects::get_object_visibility(&ctx.state.scene.world(), &object_id)
        .is_some_and(|(visible, locked)| !visible || locked)
    {
        return ToolPointerResult::PassThrough;
    }
    let Some(at) = pointer_cell(event, ctx, &object_id, instance) else {
        return ToolPointerResult::PassThrough;
    };
    let target = Target { object_id, index };
    let tool = paint(ctx.state).tool;
    let cell = paint(ctx.state).cell();
    let before = match tool {
        PaintTool::Pick => {
            let held = ctx
                .state
                .scene
                .world()
                .get::<Tilemap2DComponent>(instance)
                .map_or(0, |tilemap| tilemap.map.get(at.0, at.1));
            if let Some(tile) = tile_of(held) {
                let brush = paint(ctx.state);
                brush.tile = tile;
                brush.flip_x = held & FLIP_X != 0;
                brush.flip_y = held & FLIP_Y != 0;
                brush.tool = PaintTool::Brush;
            }
            return ToolPointerResult::Consumed;
        }
        PaintTool::Fill => {
            let writes = ctx
                .state
                .scene
                .world()
                .get::<Tilemap2DComponent>(instance)
                .map_or_else(Vec::new, |tilemap| tilemap.map.fill_writes(at, cell));
            write(ctx.state, &target, &writes)
        }
        PaintTool::Brush | PaintTool::Erase => write(
            ctx.state,
            &target,
            &[CellWrite {
                x: at.0,
                y: at.1,
                cell,
            }],
        ),
        PaintTool::Rectangle => Vec::new(),
    };
    let brush = paint(ctx.state);
    brush.hover = Some(at);
    brush.stroke = Some(Stroke {
        target,
        start: at,
        last: at,
        before,
    });
    ToolPointerResult::Consumed
}

/// The pointer moved, dragging or not.
fn follow(event: &ToolPointerEvent, ctx: &mut ToolModeContext) -> ToolPointerResult {
    let selected = selected_tilemap(ctx.state);
    let at = selected
        .as_ref()
        .and_then(|(object_id, _, instance)| pointer_cell(event, ctx, object_id, *instance));
    paint(ctx.state).hover = at;
    let (Some(at), Some(mut stroke)) = (at, paint(ctx.state).stroke.take()) else {
        return ToolPointerResult::PassThrough;
    };
    let tool = paint(ctx.state).tool;
    if matches!(tool, PaintTool::Brush | PaintTool::Erase) && at != stroke.last {
        let cell = paint(ctx.state).cell();
        let writes: Vec<CellWrite> = line(stroke.last, at)
            .into_iter()
            .map(|(x, y)| CellWrite { x, y, cell })
            .collect();
        let mut before = write(ctx.state, &stroke.target, &writes);
        // Newest first: putting back runs from the latest change.
        before.append(&mut stroke.before);
        stroke.before = before;
    }
    stroke.last = at;
    paint(ctx.state).stroke = Some(stroke);
    ToolPointerResult::Consumed
}

/// The outline of the cells from `a` to `b` (inclusive).
fn outline(
    pose: Pose,
    cell: [f32; 2],
    a: (i32, i32),
    b: (i32, i32),
    color: [f32; 4],
    into: &mut Vec<OverlayLine>,
) {
    let (x0, x1) = (a.0.min(b.0) as f32, (a.0.max(b.0) + 1) as f32);
    let (y0, y1) = (a.1.min(b.1) as f32, (a.1.max(b.1) + 1) as f32);
    let corners = [(x0, y0), (x1, y0), (x1, y1), (x0, y1)]
        .map(|(x, y)| pose.to_world([x * cell[0], y * cell[1]]));
    for i in 0..4 {
        into.push(OverlayLine {
            from: corners[i],
            to: corners[(i + 1) % 4],
            color,
            width: 1.5,
            depth: OverlayDepth::OnTop,
        });
    }
}

#[derive(Clone, Copy, Default)]
pub struct TilePaintMode;

impl ToolMode for TilePaintMode {
    fn id(&self) -> ToolModeId {
        TILE_PAINT_MODE
    }

    // Entered from the selected tilemap ([`TilePaintStart`]), not the picker.
    fn listed(&self) -> bool {
        false
    }

    fn label(&self) -> String {
        t!("Sprites.TilePaint.Mode").to_string()
    }

    fn icon(&self) -> ui::IconName {
        ui::IconName::ViewGrid
    }

    fn description(&self) -> String {
        t!("Sprites.TilePaint.Description").to_string()
    }

    fn on_mode_entered(&mut self, _: &mut ToolModeContext) {}

    fn on_mode_exited(&mut self, ctx: &mut ToolModeContext) {
        cancel(ctx.state);
        paint(ctx.state).hover = None;
    }

    fn status(&self, ctx: &ToolModeContext) -> Option<StatusReadout> {
        if !draws_2d_world(ctx.state) {
            return Some(StatusReadout {
                text: t!("Sprites.TilePaint.NotDrawnTitle").to_string(),
                tooltip: Some(t!("Sprites.TilePaint.NotDrawn").to_string()),
            });
        }
        let text = if selected_tilemap(ctx.state).is_none() {
            t!("Sprites.TilePaint.NoTilemap").to_string()
        } else {
            let brush = ctx.state.editor.plugins.get_or_default::<TilePaint>();
            t!(
                "Sprites.TilePaint.Status",
                tool = brush.tool.name(),
                tile = brush.tile
            )
            .to_string()
        };
        Some(StatusReadout {
            text,
            tooltip: Some(t!("Sprites.TilePaint.Keys").to_string()),
        })
    }

    fn overlay(&self, state: &LevelEditorState) -> ToolOverlay {
        let mut overlay = ToolOverlay::default();
        let Some((object_id, _, instance)) = selected_tilemap(state) else {
            return overlay;
        };
        let brush = state.editor.plugins.get_or_default::<TilePaint>();
        let world = state.scene.world();
        let (Some(pose), Some(tilemap)) = (
            Pose::of(&world, &object_id),
            world.get::<Tilemap2DComponent>(instance),
        ) else {
            return overlay;
        };
        let cell = tilemap.cell();
        // The owner's origin cell, so an empty map can be found.
        outline(pose, cell, (0, 0), (0, 0), GRID_COLOR, &mut overlay.lines);
        if let Some(hover) = brush.hover {
            let color = if brush.tool == PaintTool::Erase {
                ERASE_COLOR
            } else {
                CURSOR_COLOR
            };
            let from = match (&brush.stroke, brush.tool) {
                (Some(stroke), PaintTool::Rectangle) => stroke.start,
                _ => hover,
            };
            outline(pose, cell, from, hover, color, &mut overlay.lines);
        }
        overlay
    }

    fn build_panels(
        &self,
        ctx: &mut ModePanelContext<'_, '_>,
    ) -> Vec<Arc<dyn ui::dock::PanelView>> {
        let state = ctx.state.clone();
        let panel = ctx
            .cx
            .new(|cx| crate::tile_panel::TilePalettePanel::new(state, cx));
        vec![Arc::new(panel)]
    }

    fn on_pointer(
        &mut self,
        event: &ToolPointerEvent,
        ctx: &mut ToolModeContext,
    ) -> ToolPointerResult {
        let left = event.button == Some(gpui::MouseButton::Left);
        match event.kind {
            PointerKind::Down if left => press(event, ctx),
            PointerKind::Drag => follow(event, ctx),
            PointerKind::Hover => {
                follow(event, ctx);
                ToolPointerResult::PassThrough
            }
            PointerKind::Up if left => {
                if paint(ctx.state).stroke.is_none() {
                    return ToolPointerResult::PassThrough;
                }
                finish(ctx.state);
                ToolPointerResult::Consumed
            }
            _ => ToolPointerResult::PassThrough,
        }
    }

    fn on_key(&mut self, key: &Keystroke, ctx: &mut ToolModeContext) -> bool {
        if key.modifiers.modified() {
            return false;
        }
        let brush = paint(ctx.state);
        if let Some(tool) = PaintTool::ALL
            .into_iter()
            .find(|tool| tool.key() == key.key)
        {
            brush.tool = tool;
        } else if key.key == "x" {
            brush.flip_x = !brush.flip_x;
        } else if key.key == "y" {
            brush.flip_y = !brush.flip_y;
        } else {
            return false;
        }
        true
    }

    fn on_command(&mut self, command: EditorCommand, ctx: &mut ToolModeContext) -> bool {
        command == EditorCommand::Cancel && cancel(ctx.state)
    }

    fn clone_box(&self) -> Box<dyn ToolMode> {
        Box::new(*self)
    }
}

/// The toolbar button a selected tilemap has in Level Edit, which enters
/// [`TilePaintMode`].
#[derive(Clone, Copy, Default)]
pub struct TilePaintStart;

impl ToolMode for TilePaintStart {
    fn id(&self) -> ToolModeId {
        ToolModeId("sprites.tile_paint_start")
    }

    fn label(&self) -> String {
        t!("Sprites.TilePaint.Start").to_string()
    }

    fn icon(&self) -> ui::IconName {
        ui::IconName::ViewGrid
    }

    fn description(&self) -> String {
        t!("Sprites.TilePaint.Description").to_string()
    }

    fn listed(&self) -> bool {
        false
    }

    fn applies_to_selection(&self, state: &LevelEditorState) -> bool {
        selected_tilemap(state).is_some()
    }

    fn on_mode_entered(&mut self, _: &mut ToolModeContext) {}

    fn on_mode_exited(&mut self, _: &mut ToolModeContext) {}

    fn toolbar_controls(&self, _: &ToolModeContext) -> Vec<ToolWidget> {
        vec![ToolWidget::Action {
            id: "sprites.paint_tiles",
            label: self.label(),
        }]
    }

    fn on_widget(&mut self, edit: &ToolWidgetEdit, ctx: &mut ToolModeContext) {
        if matches!(
            edit,
            ToolWidgetEdit::Invoke {
                id: "sprites.paint_tiles"
            }
        ) {
            ctx.state.editor.requested_tool_mode = Some(TILE_PAINT_MODE);
        }
    }

    fn on_pointer(&mut self, _: &ToolPointerEvent, _: &mut ToolModeContext) -> ToolPointerResult {
        ToolPointerResult::PassThrough
    }

    fn clone_box(&self) -> Box<dyn ToolMode> {
        Box::new(*self)
    }
}
