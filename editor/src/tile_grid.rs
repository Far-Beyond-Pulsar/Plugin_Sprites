//! A tile set's image with its tiles as buttons over it, as the palette and the
//! tile set editor show it.

use std::path::PathBuf;

use gpui::*;
use sprites_component::TileSet;
use ui::ActiveTheme;

/// The widest the image is shown, in pixels.
const MAX_WIDTH: f32 = 320.0;
/// The largest a texel is shown.
const MAX_ZOOM: f32 = 4.0;
/// The most tiles that get a button each.
pub const MAX_TILES: u32 = 4096;

/// How a tile is marked.
#[derive(Clone, Copy, Default)]
pub struct TileMark {
    pub chosen: bool,
    pub solid: bool,
}

/// The image of `size` texels at `image`, with each of `set`'s tiles marked by
/// `mark` and calling `click` with its number.
pub fn tile_grid<V: 'static>(
    image: PathBuf,
    size: [u32; 2],
    set: &TileSet,
    mark: impl Fn(u32) -> TileMark,
    click: impl Fn(&mut V, u32, &mut Context<V>) + Clone + 'static,
    cx: &mut Context<V>,
) -> Div {
    let [width, height] = size.map(|side| side.max(1) as f32);
    let zoom = (MAX_WIDTH / width).min(MAX_ZOOM);
    let [columns, rows] = set.grid(size);
    let theme = cx.theme();
    let (accent, danger) = (theme.primary, theme.danger);
    let mut grid = div()
        .relative()
        .w(px(width * zoom))
        .h(px(height * zoom))
        .flex_shrink_0()
        .child(img(image).absolute().size_full());
    for tile in 0..(columns * rows).min(MAX_TILES) {
        let (column, row) = (tile % columns, tile / columns);
        let at = |index: u32, side: u32| (set.margin + index * (side + set.spacing)) as f32 * zoom;
        let marked = mark(tile);
        let click = click.clone();
        let mut button = div()
            .id(("tile", tile as usize))
            .absolute()
            .left(px(at(column, set.tile_width)))
            .top(px(at(row, set.tile_height)))
            .w(px(set.tile_width as f32 * zoom))
            .h(px(set.tile_height as f32 * zoom))
            .cursor_pointer()
            .on_click(cx.listener(move |view, _, _, cx| {
                click(view, tile, cx);
                cx.notify();
            }));
        if marked.solid {
            button = button.bg(danger.opacity(0.35));
        }
        if marked.chosen {
            button = button.border_2().border_color(accent);
        }
        grid = grid.child(button);
    }
    grid
}
